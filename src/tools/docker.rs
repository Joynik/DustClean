use super::process::Binary;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
};
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Engine {
    pub host: String,
    home: std::path::PathBuf,
    id: String,
    socket: (u64, u64),
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Volume {
    pub name: String,
    created: String,
    mount: String,
}
pub(super) fn simple(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['-', '.'])
        && name
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || b"._-".contains(&v))
}
fn local(host: &str, home: &Path) -> bool {
    host == "unix:///var/run/docker.sock"
        || host == format!("unix://{}/.docker/run/docker.sock", home.display())
}
fn parse_volume(name: &str, raw: &str) -> Result<Volume> {
    let v: Value = serde_json::from_str(raw)?;
    ensure!(
        simple(name)
            && v["Name"] == name
            && v["Driver"] == "local"
            && v["Scope"] == "local"
            && v.get("Options").is_some_and(
                |value| value.is_null() || value.as_object().is_some_and(|o| o.is_empty())
            ),
        "Unsupported volume"
    );
    let mount = v["Mountpoint"].as_str().context("Missing mount")?;
    ensure!(
        mount == format!("/var/lib/docker/volumes/{name}/_data"),
        "Unknown backing store"
    );
    let created = v["CreatedAt"]
        .as_str()
        .filter(|v| !v.is_empty())
        .context("Missing creation time")?;
    Ok(Volume {
        name: name.into(),
        mount: mount.into(),
        created: created.into(),
    })
}
impl Engine {
    pub fn inspect(bin: &Binary) -> Result<Self> {
        for key in [
            "DOCKER_HOST",
            "DOCKER_CONTEXT",
            "DOCKER_CONFIG",
            "DOCKER_TLS_VERIFY",
            "BUILDX_BUILDER",
            "BUILDKIT_HOST",
        ] {
            ensure!(std::env::var_os(key).is_none(), "Docker override")
        }
        Self::at_home(bin, &std::env::home_dir().context("Missing home")?)
    }
    pub(super) fn at_home(bin: &Binary, home: &Path) -> Result<Self> {
        let host = bin.probe(&[
            "context",
            "inspect",
            "--format",
            "{{.Endpoints.docker.Host}}",
        ])?;
        ensure!(local(&host, home), "Remote context");
        let meta = std::fs::metadata(&host[7..])?;
        ensure!(
            meta.file_type().is_socket()
                && (meta.uid() == 0 || meta.uid() == unsafe { libc::geteuid() }),
            "Not a local socket"
        );
        let id = bin.probe(&["--host", &host, "info", "--format", "{{.ID}}"])?;
        ensure!(!id.is_empty() && !id.contains('\n'), "Missing engine");
        Ok(Self {
            home: home.to_owned(),
            host,
            id,
            socket: (meta.dev(), meta.ino()),
        })
    }
    pub fn validate(&self, bin: &Binary) -> Result<()> {
        ensure!(self == &Self::at_home(bin, &self.home)?, "Engine changed");
        Ok(())
    }
    fn names(&self, bin: &Binary) -> Result<Vec<String>> {
        self.validate(bin)?;
        let names = bin.probe(&[
            "--host",
            &self.host,
            "volume",
            "ls",
            "--filter",
            "driver=local",
            "--filter",
            "dangling=true",
            "--quiet",
        ])?;
        Ok(names
            .lines()
            .filter(|s| simple(s))
            .map(str::to_owned)
            .collect())
    }
    pub fn volumes(&self, bin: &Binary) -> Result<Vec<Volume>> {
        Ok(self
            .names(bin)?
            .iter()
            .filter_map(|name| self.volume(bin, name).ok())
            .collect())
    }
    fn volume(&self, bin: &Binary, name: &str) -> Result<Volume> {
        let raw = bin.probe(&[
            "--host",
            &self.host,
            "volume",
            "inspect",
            "--format",
            "{{json .}}",
            name,
        ])?;
        parse_volume(name, &raw)
    }
    pub fn recheck(&self, bin: &Binary, v: &Volume) -> Result<()> {
        ensure!(
            self.names(bin)?.contains(&v.name) && self.volume(bin, &v.name)? == *v,
            "Changed or busy volume"
        );
        Ok(())
    }
    pub fn builder(&self, bin: &Binary, name: &str) -> Result<String> {
        ensure!(
            simple(name) && name != "default",
            "Select another local builder"
        );
        self.validate(bin)?;
        let raw = bin.probe(&[
            "--host",
            &self.host,
            "buildx",
            "inspect",
            name,
            "--format",
            "{{json .}}",
        ])?;
        let info: Value = serde_json::from_str(&raw)?;
        let nodes = info["Nodes"].as_array().context("Missing nodes")?;
        ensure!(
            info["Driver"] == "docker-container"
                && nodes.len() == 1
                && nodes[0]["Endpoint"] == self.host
                && info["Name"] == name,
            "Unverified builder"
        );
        Ok(nodes[0]["Name"]
            .as_str()
            .context("Missing builder identity")?
            .into())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn volume_without_backing_options_is_unverified() {
        let raw = serde_json::json!({"Name":"sample","Driver":"local","Scope":"local","CreatedAt":"today","Mountpoint":"/var/lib/docker/volumes/sample/_data"});
        assert!(parse_volume("sample", &raw.to_string()).is_err());
    }
    #[test]
    fn rejects_remote_engines_and_local_drivers_with_network_options() {
        assert!(!local("ssh://host", Path::new("/home")));
        assert!(!local("unix:///tmp/proxy", Path::new("/home")));
        let mut v = serde_json::json!({"Name":"data","Driver":"local","Scope":"local","Options":null,"CreatedAt":"today","Mountpoint":"/var/lib/docker/volumes/data/_data"});
        let old = parse_volume("data", &v.to_string()).unwrap();
        v["CreatedAt"] = "tomorrow".into();
        assert_ne!(parse_volume("data", &v.to_string()).unwrap(), old);
        v["Options"] = serde_json::json!({"type":"nfs"});
        assert!(parse_volume("data", &v.to_string()).is_err());
        assert!(!simple("--force"))
    }
}

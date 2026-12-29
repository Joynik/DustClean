mod app;

use app::Workspace;
use gpui_kit::*;

fn main() {
    gpui_kit::application().with_assets(app::Assets).run(|cx| {
        gpui_kit::init(cx);
        let saved = dustclean::storage::Store::location()
            .ok()
            .and_then(|d| dustclean::storage::Store::geometry(&d));
        let bounds = saved
            .and_then(|[x, y, width, height]| {
                let origin = point(px(x as f32), px(y as f32));
                cx.displays().iter().find_map(|d| {
                    let screen = d.bounds();
                    let width = px(width.max(820) as f32).min(screen.size.width);
                    let height = px(height.max(540) as f32).min(screen.size.height);
                    screen.contains(&origin).then(|| {
                        Bounds::new(
                            point(
                                origin.x.min(screen.right() - width),
                                origin.y.min(screen.bottom() - height),
                            ),
                            size(width, height),
                        )
                    })
                })
            })
            .unwrap_or_else(|| Bounds::centered(None, size(px(1016.), px(636.)), cx));
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("DustClean".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(20.), px(23.))),
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(820.), px(540.))),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            window.set_window_title("DustClean");
            cx.new(|cx| Workspace::new(window, cx))
        })
        .detach_and_log_err(cx);
    });
}

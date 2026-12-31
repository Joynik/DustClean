use dustclean::storage::Language;

macro_rules! messages {
    ($($name:ident: $en:literal, $ru:literal, $uk:literal;)*)=>{
        #[derive(Clone,Copy)]
        pub struct Text(pub Language);
        impl Text {
            $(pub fn $name(self)->&'static str {
                match self.0 {Language::En=>$en,Language::Ru=>$ru,Language::Uk=>$uk}
            })*
        }
    }
}

messages! {
    folders:"Folders","Папки","Папки";
    tools:"Tools","Инструменты","Інструменти";
    reclaimed:"Docker reclaimed","Docker освободил","Docker звільнив";
    history:"History","История","Історія";
    settings:"Settings","Настройки","Налаштування";
    add:"Add","Добавить","Додати";
    rescan:"Rescan","Пересчитать","Перерахувати";
    selected:"selected","выбрано","вибрано";
    total:"total","всего","усього";
    ready:"Eligible","К очистке","До очищення";
    kept:"Excluded","Исключено","Виключено";
    off:"Unselected","Не выбрано","Не вибрано";
    item:"Folder or file","Папка или файл","Папка або файл";
    rules:"Rules","Правила","Правила";
    size:"Size","Размер","Розмір";
    scanning:"Scanning…","Подсчёт…","Підрахунок…";
    missing:"Unavailable","Недоступно","Недоступно";
    partial:"Partial scan","Неполный расчёт","Неповний підрахунок";
    preview:"Preview…","Просмотр","Перегляд";
    reveal:"Reveal in Finder","Показать в Finder","Показати у Finder";
    remove:"Remove from list","Убрать из списка","Вилучити зі списку";
    edit:"Edit…","Изменить…","Змінити…";
    empty:"Add a folder or file","Добавьте папку или файл","Додайте папку або файл";
    hint:"Drop items here from Finder or use Add.","Перетащите сюда объекты из Finder или нажмите «Добавить».","Перетягніть об’єкти з Finder або натисніть «Додати».";
    readonly:"Preview only · No files will be removed","Только просмотр · Файлы останутся на месте","Лише перегляд · Файли залишаться на місці";
    language:"Language","Язык","Мова";
    appearance:"Appearance","Оформление","Оформлення";
    system:"System","Системное","Системне";
    light:"Light","Светлое","Світле";
    dark:"Dark","Тёмное","Темне";
    about:"About","О программе","Про програму";
    restore:"Restore backup","Восстановить копию","Відновити копію";
    save:"Save","Сохранить","Зберегти";
    cancel:"Cancel","Отмена","Скасувати";
    name:"Display name","Название","Назва";
    keep:"Always keep","Всегда сохранять","Завжди зберігати";
    global:"Global exclusions","Глобальные исключения","Глобальні винятки";
    pattern:"One pattern per line, e.g. *.log or Important/","По одному правилу на строку, например *.log или Important/","Одне правило в рядку, наприклад *.log або Important/";
    hidden:"Include hidden files","Учитывать скрытые файлы","Враховувати приховані файли";
    only:"Only matching items","Только по маске","Лише за маскою";
    age:"Minimum age in days (optional)","Возраст в днях (необязательно)","Вік у днях (необов’язково)";
    search:"Search paths","Поиск по пути","Пошук за шляхом";
    done:"Done","Готово","Готово";
    always:"Always exclude","Исключать всегда","Завжди виключати";
    included:"To remove","К удалению","До видалення";
    sort:"Sort by size","По размеру","За розміром";
    by_path:"Sort by path","По пути","За шляхом";
    hold:"Kept for this preview","Оставлено для этого просмотра","Залишено для цього перегляду";
    manual:"Enter path…","Ввести путь…","Ввести шлях…";
    nothing:"No matching items","Нет подходящих объектов","Немає відповідних об’єктів";
    invalid_age:"Enter a positive number of days","Укажите положительное число дней","Вкажіть додатну кількість днів";

    clean:"Clean","Очистить","Очистити";
    trash:"Move to Trash","В Корзину","У Смітник";
    delete:"Delete permanently","Удалить навсегда","Видалити назавжди";
    first:"Preview first","Сначала просмотр","Спочатку перегляд";
    confirm:"Allow permanent deletion without preview on this Mac? Files cannot be recovered from Trash.","Разрешить удаление без просмотра на этом Mac? Восстановить файлы из Корзины будет нельзя.","Дозволити видалення без перегляду на цьому Mac? Відновити файли зі Смітника буде неможливо.";
    external:"Files on {} will be permanently deleted, bypassing Trash.","Файлы на {} будут удалены навсегда, минуя Корзину.","Файли на {} буде видалено назавжди, оминаючи Смітник.";
    unknown:"Unknown or changed drive. Skipped","Диск неизвестен или заменён. Пропущено","Диск невідомий або змінений. Пропущено";
    stale:"Selection or settings changed. Open a new preview.","Выбор или настройки изменились. Откройте просмотр заново.","Вибір або налаштування змінилися. Відкрийте перегляд знову.";
    stop:"Stop","Остановить","Зупинити";
    stopping:"Stopping after the current operation…","Остановка после текущей операции…","Зупинка після поточної операції…";
    continue_run:"Continue cleaning","Продолжить очистку","Продовжити очищення";
    close_run:"Stop and close","Остановить и закрыть","Зупинити й закрити";
    results:"Results","Результаты","Результати";
    retry:"Retry failed items","Повторить для ошибок","Повторити для помилок";
    processed:"Processed","Обработано","Оброблено";
    skipped:"Skipped","Пропущено","Пропущено";
    failed:"Errors","Ошибки","Помилки";
    stopped:"Stopped","Остановлено","Зупинено";
    moved:"In Trash","В Корзине","У Смітнику";
    deleted:"Deleted","Удалено","Видалено";
    clear:"Clear history","Очистить историю","Очистити історію";
    permission:"Open privacy settings…","Открыть настройки конфиденциальности…","Відкрити параметри приватності…";
    group:"Group","Группа","Група";
    new_group:"New group","Создать группу","Створити групу";
    ungroup:"No group","Без группы","Без групи";
    order:"Manual order","Ручной порядок","Власний порядок";
    pick_keep:"Choose exceptions…","Выбрать исключения…","Вибрати винятки…";
    inside:"Select items inside this folder.","Выберите объекты внутри этой папки.","Виберіть об’єкти в цій папці.";
    reset:"Reset…","Сбросить…","Скинути…";
    export:"Export","Экспорт","Експорт";
    import:"Import","Импорт","Імпорт";
    apply:"Apply settings","Применить настройки","Застосувати налаштування";
    changes:"Review settings changes","Проверьте изменения настроек","Перевірте зміни налаштувань";
    before:"Current","Сейчас","Зараз";
    after:"Proposed","После применения","Після застосування";
    cleanup:"Cleanup","Очистка","Очищення";
    error:"Could not complete the operation","Не удалось выполнить операцию","Не вдалося виконати операцію";
    nohistory:"No runs yet","История пока пуста","Історія поки порожня";
    trash_note:"Trash still uses disk space.","Корзина занимает место на диске.","Смітник займає місце на диску.";
    expand:"Expand or collapse","Развернуть или свернуть","Розгорнути або згорнути";

    sidebar:"Sidebar width","Ширина панели","Ширина панелі";

    visible:"Show in Tools","Показывать в инструментах","Показувати в інструментах";
    copy_path:"Copy path","Скопировать путь","Скопіювати шлях";
    copy:"Copy","Копировать","Копіювати";
    project:"Choose trusted project…","Выбрать доверенный проект…","Вибрати довірений проєкт…";
    project_note:"This operation can run project code.","Операция может выполнить код проекта.","Операція може виконати код проєкту.";
    stage_left:"Could not remove temporary folder","Не удалось убрать временную папку","Не вдалося прибрати тимчасову папку";
    warnings:"Warnings","Предупреждения","Попередження";
    checking:"Checking…","Проверка…","Перевірка…";
    not_detected:"Not detected","Не найден","Не знайдено";
    unavailable:"Unavailable or unsupported","Недоступно или не поддерживается","Недоступно або не підтримується";
    tool_note:"Commands bypass Trash. They choose files at run time. Folder exclusions do not apply.","Команды обходят Корзину и выбирают файлы при запуске. Исключения папок не действуют.","Команди оминають Смітник і вибирають файли під час запуску. Винятки папок не діють.";
    estimate:"Estimates may be incomplete. Other sizes are unknown.","Оценки могут быть неполными. Остальные размеры неизвестны.","Оцінки можуть бути неповними. Інші розміри невідомі.";
    select_entries:"Select all folders and files","Выбрать все папки и файлы","Вибрати всі папки та файли";
    select_all:"Select all volumes","Выбрать все тома","Вибрати всі томи";
    no_volumes:"No eligible local volumes","Нет подходящих локальных томов","Немає придатних локальних томів";
    local_only:"Local engine unavailable or context not trusted","Локальный движок недоступен или контекст не проверен","Локальний рушій недоступний або контекст не перевірено";
    start_docker:"Start Docker Desktop","Запустить Docker Desktop","Запустити Docker Desktop";
    all_images:"All images without container references","Все образы, которые не используют контейнеры","Усі образи, які не використовують контейнери";
    all_cache:"All unused build cache","Весь неиспользуемый кэш сборки","Увесь невикористаний кеш збірки";
    creation:"Days since creation","Дней с создания","Днів від створення";
    last_use:"Days since last use","Дней с последнего использования","Днів від останнього використання";
    cache_age:"Cache age in days","Возраст кэша в днях","Вік кешу в днях";
    any:"Default","Как в программе","Як у програмі";
    custom:"Custom…","Другой срок…","Інший термін…";
    builder:"Local builder name","Имя локального сборщика","Назва локального збирача";
    scheme:"Scheme","Схема","Схема";
    pod:"Pod name (blank for all)","Название Pod (пусто для всех)","Назва Pod (порожньо для всіх)";
    scope:"Cache scope","Область кэша","Область кешу";
    repository:"Repository","Репозиторий","Репозиторій";
    choose:"Choose at least one operation.","Выберите хотя бы одну операцию.","Виберіть принаймні одну операцію.";

    protected:"This location is protected","Это расположение защищено","Це розташування захищено";
    duplicate:"This path overlaps","Путь пересекается с записью","Шлях перетинається із записом";
    invalid:"Check the path, name and rules.","Проверьте путь, название и правила.","Перевірте шлях, назву та правила.";
    damaged:"Cannot load settings. Restore a backup or import valid settings.","Не удалось загрузить настройки. Восстановите копию или импортируйте настройки.","Не вдалося завантажити налаштування. Відновіть копію або імпортуйте налаштування.";
    invalid_rule:"Invalid rule","Некорректное правило","Некоректне правило";
    include_new:"Cleanup also includes new files that match your rules.","Очистка затронет и новые файлы, подходящие под ваши правила.","Очищення також охопить нові файли, що відповідають вашим правилам.";
    changed_item:"File or folder changed","Файл или папка изменились","Файл або папка змінилися";
    unavailable_item:"File or folder unavailable","Файл или папка недоступны","Файл або папка недоступні";
    not_empty:"Folder is not empty","Папка не пуста","Папка не порожня";
    scan_skip:"Could not inspect item","Не удалось проверить объект","Не вдалося перевірити об’єкт";
    settings_skip:"Cleanup settings changed","Настройки очистки изменились","Параметри очищення змінилися";
    saved_paths:"Only some paths were saved for this run.","Для этой очистки сохранилась только часть путей.","Для цього очищення збереглася лише частина шляхів.";
    blocked:"The item changed or is unavailable","Объект изменился или недоступен","Об’єкт змінився або недоступний";
    access:"Allow folder access…","Предоставить доступ к папке…","Надати доступ до папки…";
    access_hint:"Choose the original parent folder to retry these items.","Для повтора выберите исходную родительскую папку.","Для повтору виберіть початкову батьківську папку.";
    privacy_hint:"Check folder access or macOS privacy settings before retrying.","Проверьте доступ к папке или настройки конфиденциальности macOS.","Перевірте доступ до папки або параметри приватності macOS.";
    default_on:"Selected by default","Выбрано по умолчанию","Вибрано типово";
    default_off:"Off by default","По умолчанию выключено","Типово вимкнено";
    hidden_tool:"Hidden","Скрыто","Приховано";
    actions:"Actions","Действия","Дії";
    by_name:"Sort by name","По названию","За назвою";
    trusted:"Choose trusted projects again after import.","После импорта заново выберите доверенные проекты.","Після імпорту знову виберіть довірені проєкти.";
    unknown_size:"Size unknown","Размер неизвестен","Розмір невідомий";
    review_title:"Preview","Просмотр","Перегляд";
    allow_once:"Allow for this cleanup…","Разрешить на эту очистку…","Дозволити на це очищення…";
    skip_admin:"Continue without admin access","Продолжить без прав","Продовжити без прав";
    admin_hint:"Retry this item with administrator access? The same approval applies to other selected items that need it during this cleanup. The destination stays the same.","Повторить с правами администратора? Разрешение действует только для выбранных объектов до конца этой очистки. Способ удаления не изменится.","Повторити з правами адміністратора? Дозвіл діє лише для вибраних об’єктів до кінця цього очищення. Спосіб видалення не зміниться.";
    auth_unavailable:"Authorization was cancelled or unavailable. Cleanup continued without admin access.","Разрешение отменено или недоступно. Очистка продолжилась без прав администратора.","Дозвіл скасовано або він недоступний. Очищення продовжилося без прав адміністратора.";
    admin_prompt:"DustClean needs permission to move selected items for this cleanup.","DustClean запрашивает разрешение переместить выбранные объекты для этой очистки.","DustClean запитує дозвіл перемістити вибрані об’єкти для цього очищення.";
    denied:"Access denied","Нет доступа","Немає доступу";
    general:"General","Основные","Загальні";
    destination:"Destination","Куда удалять","Куди видаляти";
    data:"Data","Данные","Дані";
    transfer:"Configuration","Конфигурация","Конфігурація";
    review_hint:"Check the selection before cleaning.","Проверять список перед очисткой.","Перевіряти список перед очищенням.";
    consent_label:"Allow permanent deletion without preview","Разрешить удаление навсегда без просмотра","Дозволити остаточне видалення без перегляду";
    python:"Python interpreter","Интерпретатор Python","Інтерпретатор Python";
    pip_shared:"Python versions may share the same pip cache.","У разных версий Python может быть общий кэш pip.","Різні версії Python можуть мати спільний кеш pip.";
    python_missing:"Choose an available Python version","Выберите доступную версию Python","Виберіть доступну версію Python";
    tool_settings:"Tool settings","Настройки инструментов","Налаштування інструментів";
    folder_settings:"Folder settings","Настройки папки","Налаштування папки";
    file_settings:"File settings","Настройки файла","Налаштування файлу";
    location:"Folder or file path","Путь к папке или файлу","Шлях до папки або файлу";
    sort_by:"Sort by","Сортировка","Сортування";
    record_hint:"The last ten cleanups appear here.","Здесь появятся последние десять очисток.","Тут з’являться останні десять очищень.";
    tool_hint:"Choose which tools appear and which operations are selected by default.","Выберите видимые инструменты и операции по умолчанию.","Виберіть видимі інструменти та типові операції.";
    command_failed:"Command failed","Команда завершилась с ошибкой","Команда завершилася помилкою";
    output:"Command output","Вывод команд","Вивід команд";
    inspect:"Preview and estimates","Просмотр и оценка","Перегляд та оцінка";
    filters:"Filters","Фильтры","Фільтри";
    select_tool:"Select tool","Выбрать инструмент","Вибрати інструмент";
    dismiss:"Dismiss","Закрыть","Закрити";
    recovery:"Restore settings","Восстановление настроек","Відновлення налаштувань";
    close_hint:"Stop after the current operation and close DustClean? Completed actions cannot be undone.","Остановить очистку после текущей операции и закрыть DustClean? Уже выполненные действия отменить нельзя.","Зупинити очищення після поточної операції й закрити DustClean? Виконані дії скасувати неможливо.";
    seconds:"s","с","с";
    back:"Back","Назад","Назад";
    configure:"Configure","Настроить","Налаштувати";
    choose_project:"Choose a trusted project in tool settings.","Выберите доверенный проект в настройках инструмента.","Виберіть довірений проєкт у налаштуваннях інструмента.";
    add_method:"How to add","Способ добавления","Спосіб додавання";
    add_cancelled:"Could not add items during cleanup or settings import. Try again when it finishes.","Во время очистки или импорта настроек добавить объекты не удалось. Повторите после завершения.","Не вдалося додати об’єкти під час очищення або імпорту налаштувань. Повторіть спробу після завершення.";
    finder:"Choose in Finder…","Выбрать в Finder…","Вибрати у Finder…";
    drop_here:"Drag a folder here","Перетащите сюда папку","Перетягніть сюди папку";
    drag_hint:"Select manual order to drag folders","Для переноса выберите ручной порядок","Для переміщення виберіть власний порядок";
    into_group:"Move to","В группу","До групи";
    place_before:"Before","Перед","Перед";
    place_after:"After","После","Після";
    edit_group:"Edit group","Изменить группу","Змінити групу";
    create:"Create","Создать","Створити";
    group_name:"Group name","Название группы","Назва групи";
    invalid_group:"Enter a unique group name.","Укажите уникальное название группы.","Вкажіть унікальну назву групи.";
    home_hint:"Use ~ for your home folder.","Можно использовать ~ для домашней папки.","Для домашньої папки можна використати ~.";
}
impl Text {
    pub fn describe(self, message: &str) -> String {
        if message.starts_with("Authorization ") {
            return self.auth_unavailable().into();
        }
        if self.0 == Language::En {
            return message.into();
        }
        for (key, label) in [
            ("Temporary directory remains: ", self.stage_left()),
            ("Duplicate of ", self.duplicate()),
            ("Path overlaps ", self.duplicate()),
            ("Protected location: ", self.protected()),
            ("Invalid rule: ", self.invalid_rule()),
        ] {
            if let Some(value) = message.strip_prefix(key) {
                return format!("{label} · {value}");
            }
        }
        if let Some((_, other)) = message.split_once(" duplicates ") {
            return format!("{} · {other}", self.duplicate());
        }
        if message.contains("permission")
            || message.contains("Permission")
            || message.contains("permitted")
        {
            return self.denied().into();
        }
        if message.starts_with("Settings changed") {
            return self.stale().into();
        }
        if message.starts_with("Cannot parse") || message.contains("configuration") {
            return self.damaged().into();
        }
        if message.contains("volume") || message.contains("engine") || message.contains("builder") {
            return self.local_only().into();
        }
        if message.starts_with("Invalid")
            || message.contains("glob")
            || message.contains("absolute path")
            || message.contains("No such file")
            || message.contains("regular file")
        {
            return self.invalid().into();
        }
        message.to_owned()
    }
}

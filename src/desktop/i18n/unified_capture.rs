//! Annotate › Screenshots and recording strings: the section, its switches,
//! and the unified capture bar's label.
//!
//! Not yet reviewed by native speakers, like their neighbouring tables.

/// Columns: Polish, Chinese (Simplified), Japanese, German, Spanish, Ukrainian.
#[rustfmt::skip]
pub(super) const TRANSLATIONS: &[(&str, [&str; 6])] = &[
    ("Screenshots and recording", ["Zrzuty ekranu i nagrywanie", "截图和录屏", "スクリーンショットと録画", "Bildschirmfotos und Aufnahmen", "Capturas y grabación", "Знімки екрана й запис"]),
    ("⌘⇧4 and ⌘⇧5 open one capture bar for a screenshot or a recording of an area, a window, or the screen", ["⌘⇧4 i ⌘⇧5 otwierają jeden pasek przechwytywania do zrzutu lub nagrania obszaru, okna albo całego ekranu", "⌘⇧4 和 ⌘⇧5 打开同一个捕获栏，用于截取或录制区域、窗口或整个屏幕", "⌘⇧4 と ⌘⇧5 で、範囲・ウインドウ・画面全体のスクリーンショットや録画用のキャプチャバーを開きます", "⌘⇧4 und ⌘⇧5 öffnen eine Aufnahmeleiste für ein Bildschirmfoto oder eine Aufnahme eines Bereichs, eines Fensters oder des Bildschirms", "⌘⇧4 y ⌘⇧5 abren una barra de captura para hacer una captura o una grabación de un área, una ventana o la pantalla", "⌘⇧4 і ⌘⇧5 відкривають одну панель захоплення для знімка або запису області, вікна чи всього екрана"]),
    ("Close cards by themselves", ["Zamykaj karty samoczynnie", "自动关闭卡片", "カードを自動で閉じる", "Karten von selbst schließen", "Cerrar las tarjetas solas", "Закривати картки самостійно"]),
    ("A card in the corner closes after five seconds, unless your pointer is on it", ["Karta w rogu zamyka się po pięciu sekundach, chyba że jest na niej wskaźnik", "角落里的卡片会在五秒后关闭，除非指针停在它上面", "隅のカードは、ポインタが乗っていなければ 5 秒後に閉じます", "Eine Karte in der Ecke schließt nach fünf Sekunden, außer der Zeiger liegt auf ihr", "Una tarjeta en la esquina se cierra a los cinco segundos, salvo que el puntero esté sobre ella", "Картка в куті закривається через п’ять секунд, якщо на ній немає вказівника"]),
    ("Capture bar", ["Pasek przechwytywania", "捕获栏", "キャプチャバー", "Aufnahmeleiste", "Barra de captura", "Панель захоплення"]),
    ("Resolution", ["Rozdzielczość", "分辨率", "解像度", "Auflösung", "Resolución", "Роздільність"]),
    ("Retina 2×", ["Retina 2×", "Retina 2×", "Retina 2×", "Retina 2×", "Retina 2×", "Retina 2×"]),
    ("1× (half size)", ["1× (połowa rozmiaru)", "1×（一半尺寸）", "1×（半分のサイズ）", "1× (halbe Größe)", "1× (mitad de tamaño)", "1× (половина розміру)"]),
    ("Codec", ["Kodek", "编码格式", "コーデック", "Codec", "Códec", "Кодек"]),
    ("Most compatible", ["Najbardziej zgodny", "兼容性最佳", "互換性が最も高い", "Am kompatibelsten", "Más compatible", "Найсумісніший"]),
    ("Smaller, up to 5K", ["Mniejszy, do 5K", "更小，最高 5K", "より小さく、最大 5K", "Kleiner, bis 5K", "Más pequeño, hasta 5K", "Менший, до 5K"]),
];

pub(super) const FRENCH: &[(&str, &str)] = &[
    (
        "Screenshots and recording",
        "Captures d’écran et enregistrement",
    ),
    (
        "⌘⇧4 and ⌘⇧5 open one capture bar for a screenshot or a recording of an area, a window, or the screen",
        "⌘⇧4 et ⌘⇧5 ouvrent une barre de capture pour une capture ou un enregistrement d’une zone, d’une fenêtre ou de l’écran",
    ),
    (
        "Close cards by themselves",
        "Fermer les vignettes d’elles-mêmes",
    ),
    (
        "A card in the corner closes after five seconds, unless your pointer is on it",
        "Une vignette dans le coin se ferme après cinq secondes, sauf si le pointeur est dessus",
    ),
    ("Capture bar", "Barre de capture"),
    ("Resolution", "Résolution"),
    ("Retina 2×", "Retina 2×"),
    ("1× (half size)", "1× (demi-taille)"),
    ("Codec", "Codec"),
    ("Most compatible", "Le plus compatible"),
    ("Smaller, up to 5K", "Plus léger, jusqu’à 5K"),
];

pub(super) const PORTUGUESE: &[(&str, &str)] = &[
    ("Screenshots and recording", "Capturas de tela e gravação"),
    (
        "⌘⇧4 and ⌘⇧5 open one capture bar for a screenshot or a recording of an area, a window, or the screen",
        "⌘⇧4 e ⌘⇧5 abrem uma barra de captura para uma captura ou gravação de uma área, uma janela ou da tela",
    ),
    ("Close cards by themselves", "Fechar os cartões sozinhos"),
    (
        "A card in the corner closes after five seconds, unless your pointer is on it",
        "Um cartão no canto fecha após cinco segundos, a menos que o ponteiro esteja sobre ele",
    ),
    ("Capture bar", "Barra de captura"),
    ("Resolution", "Resolução"),
    ("Retina 2×", "Retina 2×"),
    ("1× (half size)", "1× (metade do tamanho)"),
    ("Codec", "Codec"),
    ("Most compatible", "Mais compatível"),
    ("Smaller, up to 5K", "Menor, até 5K"),
];

pub(super) const RUSSIAN: &[(&str, &str)] = &[
    ("Screenshots and recording", "Снимки экрана и запись"),
    (
        "⌘⇧4 and ⌘⇧5 open one capture bar for a screenshot or a recording of an area, a window, or the screen",
        "⌘⇧4 и ⌘⇧5 открывают одну панель захвата для снимка или записи области, окна или всего экрана",
    ),
    (
        "Close cards by themselves",
        "Закрывать карточки самостоятельно",
    ),
    (
        "A card in the corner closes after five seconds, unless your pointer is on it",
        "Карточка в углу закрывается через пять секунд, если на ней нет указателя",
    ),
    ("Capture bar", "Панель захвата"),
    ("Resolution", "Разрешение"),
    ("Retina 2×", "Retina 2×"),
    ("1× (half size)", "1× (половина размера)"),
    ("Codec", "Кодек"),
    ("Most compatible", "Наиболее совместимый"),
    ("Smaller, up to 5K", "Меньше, до 5K"),
];

pub(super) const HUNGARIAN: &[(&str, &str)] = &[
    ("Screenshots and recording", "Képernyőképek és felvétel"),
    (
        "⌘⇧4 and ⌘⇧5 open one capture bar for a screenshot or a recording of an area, a window, or the screen",
        "A ⌘⇧4 és a ⌘⇧5 egy rögzítési sávot nyit képernyőképhez vagy felvételhez egy területről, ablakról vagy a teljes képernyőről",
    ),
    ("Close cards by themselves", "Kártyák automatikus bezárása"),
    (
        "A card in the corner closes after five seconds, unless your pointer is on it",
        "A sarokban lévő kártya öt másodperc után bezárul, hacsak nincs rajta a mutató",
    ),
    ("Capture bar", "Rögzítési sáv"),
    ("Resolution", "Felbontás"),
    ("Retina 2×", "Retina 2×"),
    ("1× (half size)", "1× (fele méret)"),
    ("Codec", "Kodek"),
    ("Most compatible", "Leginkább kompatibilis"),
    ("Smaller, up to 5K", "Kisebb, akár 5K"),
];

pub(super) const TURKISH: &[(&str, &str)] = &[
    ("Screenshots and recording", "Ekran görüntüleri ve kayıt"),
    (
        "⌘⇧4 and ⌘⇧5 open one capture bar for a screenshot or a recording of an area, a window, or the screen",
        "⌘⇧4 ve ⌘⇧5, bir alanın, pencerenin veya ekranın görüntüsünü almak ya da kaydını yapmak için tek bir yakalama çubuğu açar",
    ),
    ("Close cards by themselves", "Kartları kendiliğinden kapat"),
    (
        "A card in the corner closes after five seconds, unless your pointer is on it",
        "Köşedeki kart, işaretçi üzerinde değilse beş saniye sonra kapanır",
    ),
    ("Capture bar", "Yakalama çubuğu"),
    ("Resolution", "Çözünürlük"),
    ("Retina 2×", "Retina 2×"),
    ("1× (half size)", "1× (yarı boyut)"),
    ("Codec", "Kodek"),
    ("Most compatible", "En uyumlu"),
    ("Smaller, up to 5K", "Daha küçük, 5K’ya kadar"),
];

//! General › Advanced › Bluetooth audio strings: the card's title, its
//! High-quality AirPods audio and Keep Bluetooth microphone warm rows, the
//! warm timeout, and the live status note.
//!
//! Not yet reviewed by native speakers, like their neighbouring tables.

/// Columns: Polish, Chinese (Simplified), Japanese, German, Spanish, Ukrainian.
#[rustfmt::skip]
pub(super) const TRANSLATIONS: &[(&str, [&str; 6])] = &[
    ("Bluetooth audio", ["Dźwięk Bluetooth", "蓝牙音频", "Bluetooth オーディオ", "Bluetooth-Audio", "Audio Bluetooth", "Звук Bluetooth"]),
    ("High-quality AirPods audio", ["Wysoka jakość dźwięku AirPods", "AirPods 高品质音频", "AirPods の高音質オーディオ", "AirPods-Audio in hoher Qualität", "Audio de alta calidad en AirPods", "Висока якість звуку AirPods"]),
    ("Keeps AirPods Pro 2, AirPods 4, and later in 48 kHz stereo instead of call quality while Hex uses their microphone", ["Utrzymuje AirPods Pro 2, AirPods 4 i nowsze w stereo 48 kHz zamiast jakości rozmowy, gdy Hex używa ich mikrofonu", "Hex 使用 AirPods Pro 2、AirPods 4 及更新机型的麦克风时，让音频保持 48 kHz 立体声，而不是通话音质", "Hex が AirPods Pro 2、AirPods 4 以降のマイクを使う間、通話品質ではなく 48 kHz ステレオを保ちます", "Hält AirPods Pro 2, AirPods 4 und neuer in 48-kHz-Stereo statt Anrufqualität, während Hex ihr Mikrofon nutzt", "Mantiene los AirPods Pro 2, AirPods 4 y posteriores en estéreo de 48 kHz en lugar de calidad de llamada mientras Hex usa su micrófono", "Тримає AirPods Pro 2, AirPods 4 і новіші в стерео 48 кГц замість якості дзвінка, поки Hex використовує їхній мікрофон"]),
    ("Keep Bluetooth microphone warm", ["Utrzymuj mikrofon Bluetooth w gotowości", "保持蓝牙麦克风常开", "Bluetooth マイクを待機状態に保つ", "Bluetooth-Mikrofon warm halten", "Mantener activo el micrófono Bluetooth", "Тримати мікрофон Bluetooth напоготові"]),
    ("Keeps a Bluetooth headset's microphone open between dictations so recording starts right away", ["Pozostawia mikrofon zestawu Bluetooth otwarty między dyktowaniami, aby nagrywanie ruszało od razu", "在两次听写之间保持蓝牙耳机麦克风开启，让录音立即开始", "音声入力の合間も Bluetooth ヘッドセットのマイクを開いたままにし、録音をすぐに開始します", "Lässt das Mikrofon eines Bluetooth-Headsets zwischen Diktaten geöffnet, damit die Aufnahme sofort startet", "Mantiene abierto el micrófono de unos auriculares Bluetooth entre dictados para que la grabación empiece al instante", "Залишає мікрофон гарнітури Bluetooth відкритим між диктуваннями, щоб запис починався миттєво"]),
    ("Warm timeout", ["Limit gotowości", "常开超时", "待機のタイムアウト", "Warmhalte-Zeitlimit", "Tiempo de espera activo", "Тайм-аут готовності"]),
    ("Lets the headset go back to music audio after this long away from the keyboard and mouse with nothing playing", ["Przywraca zestawowi dźwięk muzyczny po tak długim czasie bez klawiatury i myszy, gdy nic nie gra", "离开键盘和鼠标这么久且没有播放内容时，让耳机恢复音乐音质", "キーボードとマウスから離れて何も再生していない状態がこの時間続くと、ヘッドセットを音楽用オーディオに戻します", "Schaltet das Headset nach dieser Zeit ohne Tastatur und Maus und ohne Wiedergabe zurück auf Musikaudio", "Devuelve los auriculares al audio de música tras este tiempo sin usar el teclado ni el ratón y sin nada en reproducción", "Повертає гарнітурі музичний звук, якщо стільки часу немає дій з клавіатурою та мишею і нічого не відтворюється"]),
    ("Never", ["Nigdy", "从不", "しない", "Nie", "Nunca", "Ніколи"]),
    ("macOS turned off high-quality AirPods audio. A Bluetooth mouse or keyboard it can't share the radio with usually causes this", ["macOS wyłączył wysoką jakość dźwięku AirPods. Zwykle powoduje to mysz lub klawiatura Bluetooth, z którą nie może dzielić łącza radiowego", "macOS 关闭了 AirPods 高品质音频。通常是因为蓝牙鼠标或键盘无法与其共用无线电", "macOS が AirPods の高音質オーディオをオフにしました。無線を共有できない Bluetooth マウスやキーボードが原因であることが多いです", "macOS hat AirPods-Audio in hoher Qualität ausgeschaltet. Meist liegt das an einer Bluetooth-Maus oder -Tastatur, mit der es die Funkverbindung nicht teilen kann", "macOS desactivó el audio de alta calidad en AirPods. Suele deberse a un ratón o teclado Bluetooth con el que no puede compartir la radio", "macOS вимкнула високу якість звуку AirPods. Зазвичай це через мишу чи клавіатуру Bluetooth, з якою вона не може ділити радіоканал"]),
    ("Switching to high-quality audio when playback pauses", ["Przełączenie na wysoką jakość dźwięku nastąpi po wstrzymaniu odtwarzania", "播放暂停时切换到高品质音频", "再生が一時停止したら高音質オーディオに切り替えます", "Wechselt zu Audio in hoher Qualität, sobald die Wiedergabe pausiert", "Cambiará a audio de alta calidad cuando se pause la reproducción", "Перемкнеться на високу якість звуку, щойно відтворення призупиниться"]),
    ("AirPods are at 24 kHz. Hex switches them to 48 kHz at the next pause", ["AirPods działają z częstotliwością 24 kHz. Hex przełączy je na 48 kHz przy następnej pauzie", "AirPods 当前为 24 kHz。Hex 会在下次暂停时切换到 48 kHz", "AirPods は 24 kHz です。次の一時停止で Hex が 48 kHz に切り替えます", "AirPods laufen mit 24 kHz. Hex schaltet sie bei der nächsten Pause auf 48 kHz", "Los AirPods están a 24 kHz. Hex los cambiará a 48 kHz en la próxima pausa", "AirPods працюють на 24 кГц. Hex перемкне їх на 48 кГц під час наступної паузи"]),
    ("Idle", ["Bezczynny", "空闲", "待機中", "Inaktiv", "Inactivo", "Неактивний"]),
    ("Active · {} kHz", ["Aktywny · {} kHz", "已启用 · {} kHz", "有効 · {} kHz", "Aktiv · {} kHz", "Activo · {} kHz", "Активний · {} кГц"]),
    ("Waiting for a pause", ["Czeka na pauzę", "等待暂停", "一時停止を待機中", "Wartet auf eine Pause", "Esperando una pausa", "Очікує паузи"]),
    ("24 kHz", ["24 kHz", "24 kHz", "24 kHz", "24 kHz", "24 kHz", "24 кГц"]),
    ("Blocked by macOS", ["Zablokowane przez macOS", "被 macOS 阻止", "macOS によりブロック", "Von macOS blockiert", "Bloqueado por macOS", "Заблоковано macOS"]),
    ("Switches to 48 kHz when Hex uses the AirPods microphone", ["Przełącza na 48 kHz, gdy Hex używa mikrofonu AirPods", "Hex 使用 AirPods 麦克风时切换到 48 kHz", "Hex が AirPods のマイクを使うと 48 kHz に切り替わります", "Wechselt auf 48 kHz, wenn Hex das AirPods-Mikrofon nutzt", "Cambia a 48 kHz cuando Hex usa el micrófono de los AirPods", "Перемикається на 48 кГц, коли Hex використовує мікрофон AirPods"]),
];

pub(super) const FRENCH: &[(&str, &str)] = &[
    ("Bluetooth audio", "Audio Bluetooth"),
    ("High-quality AirPods audio", "Audio AirPods haute qualité"),
    (
        "Keeps AirPods Pro 2, AirPods 4, and later in 48 kHz stereo instead of call quality while Hex uses their microphone",
        "Garde les AirPods Pro 2, AirPods 4 et ultérieurs en stéréo 48 kHz plutôt qu'en qualité d'appel pendant que Hex utilise leur micro",
    ),
    (
        "Keep Bluetooth microphone warm",
        "Garder le micro Bluetooth prêt",
    ),
    (
        "Keeps a Bluetooth headset's microphone open between dictations so recording starts right away",
        "Garde le micro d'un casque ou d'écouteurs Bluetooth ouvert entre les dictées pour démarrer l'enregistrement tout de suite",
    ),
    ("Warm timeout", "Délai de veille"),
    (
        "Lets the headset go back to music audio after this long away from the keyboard and mouse with nothing playing",
        "Remet le casque en audio musique après ce délai sans clavier ni souris et sans lecture en cours",
    ),
    ("Never", "Jamais"),
    (
        "macOS turned off high-quality AirPods audio. A Bluetooth mouse or keyboard it can't share the radio with usually causes this",
        "macOS a désactivé l'audio AirPods haute qualité. C'est souvent dû à une souris ou un clavier Bluetooth avec lequel il ne peut pas partager la radio",
    ),
    (
        "Switching to high-quality audio when playback pauses",
        "Passage à l'audio haute qualité dès que la lecture est en pause",
    ),
    (
        "AirPods are at 24 kHz. Hex switches them to 48 kHz at the next pause",
        "Les AirPods sont à 24 kHz. Hex les passe à 48 kHz à la prochaine pause",
    ),
    ("Idle", "Inactif"),
    ("Active · {} kHz", "Actif · {} kHz"),
    ("Waiting for a pause", "En attente d'une pause"),
    ("24 kHz", "24 kHz"),
    ("Blocked by macOS", "Bloqué par macOS"),
    (
        "Switches to 48 kHz when Hex uses the AirPods microphone",
        "Passe à 48 kHz quand Hex utilise le micro des AirPods",
    ),
];

pub(super) const PORTUGUESE: &[(&str, &str)] = &[
    ("Bluetooth audio", "Áudio Bluetooth"),
    (
        "High-quality AirPods audio",
        "Áudio de alta qualidade nos AirPods",
    ),
    (
        "Keeps AirPods Pro 2, AirPods 4, and later in 48 kHz stereo instead of call quality while Hex uses their microphone",
        "Mantém AirPods Pro 2, AirPods 4 e posteriores em estéreo de 48 kHz em vez de qualidade de chamada enquanto o Hex usa o microfone deles",
    ),
    (
        "Keep Bluetooth microphone warm",
        "Manter microfone Bluetooth aquecido",
    ),
    (
        "Keeps a Bluetooth headset's microphone open between dictations so recording starts right away",
        "Mantém o microfone de um fone Bluetooth aberto entre os ditados para a gravação começar na hora",
    ),
    ("Warm timeout", "Tempo de aquecimento"),
    (
        "Lets the headset go back to music audio after this long away from the keyboard and mouse with nothing playing",
        "Devolve o fone ao áudio de música após esse tempo sem teclado e mouse e sem nada tocando",
    ),
    ("Never", "Nunca"),
    (
        "macOS turned off high-quality AirPods audio. A Bluetooth mouse or keyboard it can't share the radio with usually causes this",
        "O macOS desativou o áudio de alta qualidade nos AirPods. Isso costuma ser causado por um mouse ou teclado Bluetooth com o qual ele não consegue compartilhar o rádio",
    ),
    (
        "Switching to high-quality audio when playback pauses",
        "Mudando para áudio de alta qualidade quando a reprodução pausar",
    ),
    (
        "AirPods are at 24 kHz. Hex switches them to 48 kHz at the next pause",
        "Os AirPods estão em 24 kHz. O Hex os muda para 48 kHz na próxima pausa",
    ),
    ("Idle", "Inativo"),
    ("Active · {} kHz", "Ativo · {} kHz"),
    ("Waiting for a pause", "Aguardando uma pausa"),
    ("24 kHz", "24 kHz"),
    ("Blocked by macOS", "Bloqueado pelo macOS"),
    (
        "Switches to 48 kHz when Hex uses the AirPods microphone",
        "Muda para 48 kHz quando o Hex usa o microfone dos AirPods",
    ),
];

pub(super) const RUSSIAN: &[(&str, &str)] = &[
    ("Bluetooth audio", "Звук Bluetooth"),
    (
        "High-quality AirPods audio",
        "Высокое качество звука AirPods",
    ),
    (
        "Keeps AirPods Pro 2, AirPods 4, and later in 48 kHz stereo instead of call quality while Hex uses their microphone",
        "Держит AirPods Pro 2, AirPods 4 и новее в стерео 48 кГц вместо качества звонка, пока Hex использует их микрофон",
    ),
    (
        "Keep Bluetooth microphone warm",
        "Держать микрофон Bluetooth наготове",
    ),
    (
        "Keeps a Bluetooth headset's microphone open between dictations so recording starts right away",
        "Оставляет микрофон Bluetooth-гарнитуры открытым между диктовками, чтобы запись начиналась сразу",
    ),
    ("Warm timeout", "Тайм-аут готовности"),
    (
        "Lets the headset go back to music audio after this long away from the keyboard and mouse with nothing playing",
        "Возвращает гарнитуре музыкальный звук, если столько времени нет действий с клавиатурой и мышью и ничего не играет",
    ),
    ("Never", "Никогда"),
    (
        "macOS turned off high-quality AirPods audio. A Bluetooth mouse or keyboard it can't share the radio with usually causes this",
        "macOS отключила высокое качество звука AirPods. Обычно причина в Bluetooth-мыши или клавиатуре, с которой она не может делить радиоканал",
    ),
    (
        "Switching to high-quality audio when playback pauses",
        "Переключится на высокое качество звука, когда воспроизведение встанет на паузу",
    ),
    (
        "AirPods are at 24 kHz. Hex switches them to 48 kHz at the next pause",
        "AirPods работают на 24 кГц. Hex переключит их на 48 кГц на следующей паузе",
    ),
    ("Idle", "Не активно"),
    ("Active · {} kHz", "Активно · {} кГц"),
    ("Waiting for a pause", "Ожидает паузы"),
    ("24 kHz", "24 кГц"),
    ("Blocked by macOS", "Заблокировано macOS"),
    (
        "Switches to 48 kHz when Hex uses the AirPods microphone",
        "Переключается на 48 кГц, когда Hex использует микрофон AirPods",
    ),
];

pub(super) const HUNGARIAN: &[(&str, &str)] = &[
    ("Bluetooth audio", "Bluetooth-hang"),
    ("High-quality AirPods audio", "Kiváló minőségű AirPods-hang"),
    (
        "Keeps AirPods Pro 2, AirPods 4, and later in 48 kHz stereo instead of call quality while Hex uses their microphone",
        "Az AirPods Pro 2, AirPods 4 és újabb modelleket hívásminőség helyett 48 kHz-es sztereóban tartja, amíg a Hex a mikrofonjukat használja",
    ),
    (
        "Keep Bluetooth microphone warm",
        "Bluetooth-mikrofon készenlétben tartása",
    ),
    (
        "Keeps a Bluetooth headset's microphone open between dictations so recording starts right away",
        "Nyitva tartja a Bluetooth-headset mikrofonját a diktálások között, így a felvétel azonnal indul",
    ),
    ("Warm timeout", "Készenlét időkorlátja"),
    (
        "Lets the headset go back to music audio after this long away from the keyboard and mouse with nothing playing",
        "Ennyi idő után visszaállítja a headsetet zenei hangra, ha nem használod a billentyűzetet és az egeret, és semmi sem szól",
    ),
    ("Never", "Soha"),
    (
        "macOS turned off high-quality AirPods audio. A Bluetooth mouse or keyboard it can't share the radio with usually causes this",
        "A macOS kikapcsolta a kiváló minőségű AirPods-hangot. Ezt általában egy Bluetooth-egér vagy -billentyűzet okozza, amellyel nem tudja megosztani a rádiót",
    ),
    (
        "Switching to high-quality audio when playback pauses",
        "Kiváló minőségű hangra vált, amikor a lejátszás szünetel",
    ),
    (
        "AirPods are at 24 kHz. Hex switches them to 48 kHz at the next pause",
        "Az AirPods 24 kHz-en szól. A Hex a következő szünetben 48 kHz-re váltja",
    ),
    ("Idle", "Tétlen"),
    ("Active · {} kHz", "Aktív · {} kHz"),
    ("Waiting for a pause", "Szünetre vár"),
    ("24 kHz", "24 kHz"),
    ("Blocked by macOS", "A macOS letiltotta"),
    (
        "Switches to 48 kHz when Hex uses the AirPods microphone",
        "48 kHz-re vált, amikor a Hex az AirPods mikrofonját használja",
    ),
];

pub(super) const TURKISH: &[(&str, &str)] = &[
    ("Bluetooth audio", "Bluetooth sesi"),
    ("High-quality AirPods audio", "Yüksek kaliteli AirPods sesi"),
    (
        "Keeps AirPods Pro 2, AirPods 4, and later in 48 kHz stereo instead of call quality while Hex uses their microphone",
        "Hex mikrofonlarını kullanırken AirPods Pro 2, AirPods 4 ve sonrasını arama kalitesi yerine 48 kHz stereoda tutar",
    ),
    (
        "Keep Bluetooth microphone warm",
        "Bluetooth mikrofonunu hazır tut",
    ),
    (
        "Keeps a Bluetooth headset's microphone open between dictations so recording starts right away",
        "Kayıt hemen başlasın diye Bluetooth kulaklığın mikrofonunu dikteler arasında açık tutar",
    ),
    ("Warm timeout", "Hazır tutma süresi"),
    (
        "Lets the headset go back to music audio after this long away from the keyboard and mouse with nothing playing",
        "Klavye ve fareden bu kadar uzak kalındığında ve hiçbir şey çalmıyorsa kulaklığı müzik sesine döndürür",
    ),
    ("Never", "Asla"),
    (
        "macOS turned off high-quality AirPods audio. A Bluetooth mouse or keyboard it can't share the radio with usually causes this",
        "macOS yüksek kaliteli AirPods sesini kapattı. Bunun nedeni genellikle radyoyu paylaşamadığı bir Bluetooth fare veya klavyedir",
    ),
    (
        "Switching to high-quality audio when playback pauses",
        "Oynatma duraklayınca yüksek kaliteli sese geçilecek",
    ),
    (
        "AirPods are at 24 kHz. Hex switches them to 48 kHz at the next pause",
        "AirPods 24 kHz'de. Hex bir sonraki duraklamada 48 kHz'e geçirir",
    ),
    ("Idle", "Boşta"),
    ("Active · {} kHz", "Etkin · {} kHz"),
    ("Waiting for a pause", "Duraklama bekleniyor"),
    ("24 kHz", "24 kHz"),
    ("Blocked by macOS", "macOS tarafından engellendi"),
    (
        "Switches to 48 kHz when Hex uses the AirPods microphone",
        "Hex AirPods mikrofonunu kullandığında 48 kHz'e geçer",
    ),
];

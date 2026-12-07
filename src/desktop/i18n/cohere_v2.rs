//! Cohere Transcribe 2 Nano's picker blurb and the replaced Cohere
//! Transcribe's, kept beside [`super::TRANSLATIONS`] so the main tables stay
//! under the source cap. Cohere Transcribe 2 reuses the first Cohere blurb.
//!
//! Columns: Polish, Chinese (Simplified), Japanese, German, Spanish, Ukrainian.

#[rustfmt::skip]
pub(super) const TRANSLATIONS: &[(&str, [&str; 6])] = &[
    ("Nearly as accurate in 14 languages, at a quarter of the size", ["Prawie tak samo dokładny w 14 językach, przy czwartej części rozmiaru", "在 14 种语言中几乎同样准确，体积只有四分之一", "14 言語でほぼ同じ精度、サイズは 4 分の 1", "Fast so genau in 14 Sprachen, bei einem Viertel der Größe", "Casi igual de preciso en 14 idiomas, con una cuarta parte del tamaño", "Майже така ж точна для 14 мов, за чверть розміру"]),
    ("The older Cohere model. Cohere Transcribe 2 replaces it", ["Starszy model Cohere. Zastępuje go Cohere Transcribe 2", "旧版 Cohere 模型。Cohere Transcribe 2 取代了它", "以前の Cohere モデル。Cohere Transcribe 2 に置き換わりました", "Das ältere Cohere-Modell. Cohere Transcribe 2 ersetzt es", "El modelo anterior de Cohere. Cohere Transcribe 2 lo sustituye", "Старіша модель Cohere. Її замінює Cohere Transcribe 2"]),
];

pub(super) const FRENCH: &[(&str, &str)] = &[
    (
        "Nearly as accurate in 14 languages, at a quarter of the size",
        "Presque aussi précis en 14 langues, pour un quart de la taille",
    ),
    (
        "The older Cohere model. Cohere Transcribe 2 replaces it",
        "L’ancien modèle Cohere. Cohere Transcribe 2 le remplace",
    ),
];

pub(super) const PORTUGUESE: &[(&str, &str)] = &[
    (
        "Nearly as accurate in 14 languages, at a quarter of the size",
        "Quase tão preciso em 14 idiomas, com um quarto do tamanho",
    ),
    (
        "The older Cohere model. Cohere Transcribe 2 replaces it",
        "O modelo anterior da Cohere. O Cohere Transcribe 2 o substitui",
    ),
];

pub(super) const RUSSIAN: &[(&str, &str)] = &[
    (
        "Nearly as accurate in 14 languages, at a quarter of the size",
        "Почти так же точна на 14 языках, при четверти размера",
    ),
    (
        "The older Cohere model. Cohere Transcribe 2 replaces it",
        "Прежняя модель Cohere. Её заменяет Cohere Transcribe 2",
    ),
];

pub(super) const HUNGARIAN: &[(&str, &str)] = &[
    (
        "Nearly as accurate in 14 languages, at a quarter of the size",
        "Majdnem olyan pontos 14 nyelven, negyedakkora méretben",
    ),
    (
        "The older Cohere model. Cohere Transcribe 2 replaces it",
        "A korábbi Cohere-modell. A Cohere Transcribe 2 váltja fel",
    ),
];

pub(super) const TURKISH: &[(&str, &str)] = &[
    (
        "Nearly as accurate in 14 languages, at a quarter of the size",
        "14 dilde neredeyse aynı doğrulukta, dörtte bir boyutta",
    ),
    (
        "The older Cohere model. Cohere Transcribe 2 replaces it",
        "Eski Cohere modeli. Yerini Cohere Transcribe 2 alıyor",
    ),
];

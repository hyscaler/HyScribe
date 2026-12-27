// SPDX-License-Identifier: AGPL-3.0-or-later

//! The names SimplePie's `Parse\Date` reads, from its tables as WordPress 7.2
//! ships them. They match byte for byte but for the case of ASCII letters.

/// The names of a week's days, Monday 1: English, then Dutch, French, German,
/// Italian, Spanish, Finnish, Hungarian, Greek and Russian.
#[rustfmt::skip]
pub(super) const DAYS: [(&str, i64); 85] = [
    ("mon", 1), ("monday", 1), ("tue", 2), ("tuesday", 2), ("wed", 3), ("wednesday", 3),
    ("thu", 4), ("thursday", 4), ("fri", 5), ("friday", 5), ("sat", 6), ("saturday", 6),
    ("sun", 7), ("sunday", 7), ("maandag", 1), ("dinsdag", 2), ("woensdag", 3), ("donderdag", 4),
    ("vrijdag", 5), ("zaterdag", 6), ("zondag", 7), ("lundi", 1), ("mardi", 2), ("mercredi", 3),
    ("jeudi", 4), ("vendredi", 5), ("samedi", 6), ("dimanche", 7), ("montag", 1), ("mo", 1),
    ("dienstag", 2), ("di", 2), ("mittwoch", 3), ("mi", 3), ("donnerstag", 4), ("do", 4),
    ("freitag", 5), ("fr", 5), ("samstag", 6), ("sa", 6), ("sonnabend", 6), ("so", 7),
    ("sonntag", 7), ("lunedì", 1), ("martedì", 2), ("mercoledì", 3), ("giovedì", 4),
    ("venerdì", 5), ("sabato", 6), ("domenica", 7), ("lunes", 1), ("martes", 2), ("miércoles", 3),
    ("jueves", 4), ("viernes", 5), ("sábado", 6), ("domingo", 7), ("maanantai", 1),
    ("tiistai", 2), ("keskiviikko", 3), ("torstai", 4), ("perjantai", 5), ("lauantai", 6),
    ("sunnuntai", 7), ("hétfő", 1), ("kedd", 2), ("szerda", 3), ("csütörtok", 4), ("péntek", 5),
    ("szombat", 6), ("vasárnap", 7), ("Δευ", 1), ("Τρι", 2), ("Τετ", 3), ("Πεμ", 4), ("Παρ", 5),
    ("Σαβ", 6), ("Κυρ", 7), ("Пн.", 1), ("Вт.", 2), ("Ср.", 3), ("Чт.", 4), ("Пт.", 5),
    ("Сб.", 6), ("Вс.", 7),
];

/// The names of the months, in the same languages.
#[rustfmt::skip]
pub(super) const MONTHS: [(&str, i64); 136] = [
    ("jan", 1), ("january", 1), ("feb", 2), ("february", 2), ("mar", 3), ("march", 3), ("apr", 4),
    ("april", 4), ("may", 5), ("jun", 6), ("june", 6), ("jul", 7), ("july", 7), ("aug", 8),
    ("august", 8), ("sep", 9), ("september", 9), ("oct", 10), ("october", 10), ("nov", 11),
    ("november", 11), ("dec", 12), ("december", 12), ("januari", 1), ("februari", 2),
    ("maart", 3), ("mei", 5), ("juni", 6), ("juli", 7), ("augustus", 8), ("oktober", 10),
    ("janvier", 1), ("février", 2), ("mars", 3), ("avril", 4), ("mai", 5), ("juin", 6),
    ("juillet", 7), ("août", 8), ("septembre", 9), ("octobre", 10), ("novembre", 11),
    ("décembre", 12), ("januar", 1), ("februar", 2), ("märz", 3), ("mär", 3), ("okt", 10),
    ("dezember", 12), ("dez", 12), ("gennaio", 1), ("febbraio", 2), ("marzo", 3), ("aprile", 4),
    ("maggio", 5), ("giugno", 6), ("luglio", 7), ("agosto", 8), ("settembre", 9), ("ottobre", 10),
    ("dicembre", 12), ("enero", 1), ("febrero", 2), ("abril", 4), ("mayo", 5), ("junio", 6),
    ("julio", 7), ("septiembre", 9), ("setiembre", 9), ("octubre", 10), ("noviembre", 11),
    ("diciembre", 12), ("tammikuu", 1), ("helmikuu", 2), ("maaliskuu", 3), ("huhtikuu", 4),
    ("toukokuu", 5), ("kesäkuu", 6), ("heinäkuu", 7), ("elokuu", 8), ("suuskuu", 9),
    ("lokakuu", 10), ("marras", 11), ("joulukuu", 12), ("január", 1), ("február", 2),
    ("március", 3), ("április", 4), ("május", 5), ("június", 6), ("július", 7), ("augusztus", 8),
    ("szeptember", 9), ("október", 10), ("Ιαν", 1), ("Φεβ", 2), ("Μάώ", 3), ("Μαώ", 3),
    ("Απρ", 4), ("Μάι", 5), ("Μαϊ", 5), ("Μαι", 5), ("Ιούν", 6), ("Ιον", 6), ("Ιούλ", 7),
    ("Ιολ", 7), ("Αύγ", 8), ("Αυγ", 8), ("Σεπ", 9), ("Οκτ", 10), ("Νοέ", 11), ("Δεκ", 12),
    ("Янв", 1), ("января", 1), ("Фев", 2), ("февраля", 2), ("Мар", 3), ("марта", 3), ("Апр", 4),
    ("апреля", 4), ("Май", 5), ("мая", 5), ("Июн", 6), ("июня", 6), ("Июл", 7), ("июля", 7),
    ("Авг", 8), ("августа", 8), ("Сен", 9), ("сентября", 9), ("Окт", 10), ("октября", 10),
    ("Ноя", 11), ("ноября", 11), ("Дек", 12), ("декабря", 12),
];

/// Time zones and their seconds from UTC, where the first of two of a name
/// counts.
#[rustfmt::skip]
pub(super) const ZONES: [(&str, i64); 199] = [
    ("ACDT", 37_800), ("ACIT", 28_800), ("ACST", 34_200), ("ACT", -18_000), ("ACWDT", 35_100),
    ("ACWST", 31_500), ("AEDT", 39_600), ("AEST", 36_000), ("AFT", 16_200), ("AKDT", -28_800),
    ("AKST", -32_400), ("AMDT", 18_000), ("AMT", -14_400), ("ANAST", 46_800), ("ANAT", 43_200),
    ("ART", -10_800), ("AZOST", -3600), ("AZST", 18_000), ("AZT", 14_400), ("BIOT", 21_600),
    ("BIT", -43_200), ("BOT", -14_400), ("BRST", -7200), ("BRT", -10_800), ("BST", 3600),
    ("BTT", 21_600), ("CAST", 18_000), ("CAT", 7200), ("CCT", 23_400), ("CDT", -18_000),
    ("CEDT", 7200), ("CEST", 7200), ("CET", 3600), ("CGST", -7200), ("CGT", -10_800),
    ("CHADT", 49_500), ("CHAST", 45_900), ("CIST", -28_800), ("CKT", -36_000), ("CLDT", -10_800),
    ("CLST", -14_400), ("COT", -18_000), ("CST", -21_600), ("CVT", -3600), ("CXT", 25_200),
    ("DAVT", 25_200), ("DTAT", 36_000), ("EADT", -18_000), ("EAST", -21_600), ("EAT", 10_800),
    ("ECT", -18_000), ("EDT", -14_400), ("EEST", 10_800), ("EET", 7200), ("EGT", -3600),
    ("EKST", 21_600), ("EST", -18_000), ("FJT", 43_200), ("FKDT", -10_800), ("FKST", -14_400),
    ("FNT", -7200), ("GALT", -21_600), ("GEDT", 14_400), ("GEST", 10_800), ("GFT", -10_800),
    ("GILT", 43_200), ("GIT", -32_400), ("GST", 14_400), ("GYT", -14_400), ("HAA", -10_800),
    ("HAC", -18_000), ("HADT", -32_400), ("HAE", -14_400), ("HAP", -25_200), ("HAR", -21_600),
    ("HAST", -36_000), ("HAT", -9000), ("HAY", -28_800), ("HKST", 28_800), ("HMT", 18_000),
    ("HNA", -14_400), ("HNC", -21_600), ("HNE", -18_000), ("HNP", -28_800), ("HNR", -25_200),
    ("HNT", -12_600), ("HNY", -32_400), ("IRDT", 16_200), ("IRKST", 32_400), ("IRKT", 28_800),
    ("IRST", 12_600), ("JFDT", -10_800), ("JFST", -14_400), ("JST", 32_400), ("KGST", 21_600),
    ("KGT", 18_000), ("KOST", 39_600), ("KOVST", 28_800), ("KOVT", 25_200), ("KRAST", 28_800),
    ("KRAT", 25_200), ("KST", 32_400), ("LHDT", 39_600), ("LHST", 37_800), ("LINT", 50_400),
    ("LKT", 21_600), ("MAGST", 43_200), ("MAGT", 39_600), ("MAWT", 21_600), ("MDT", -21_600),
    ("MESZ", 7200), ("MEZ", 3600), ("MHT", 43_200), ("MIT", -34_200), ("MNST", 32_400),
    ("MSDT", 14_400), ("MSST", 10_800), ("MST", -25_200), ("MUT", 14_400), ("MVT", 18_000),
    ("MYT", 28_800), ("NCT", 39_600), ("NDT", -9000), ("NFT", 41_400), ("NMIT", 36_000),
    ("NOVST", 25_200), ("NOVT", 21_600), ("NPT", 20_700), ("NRT", 43_200), ("NST", -12_600),
    ("NUT", -39_600), ("NZDT", 46_800), ("NZST", 43_200), ("OMSST", 25_200), ("OMST", 21_600),
    ("PDT", -25_200), ("PET", -18_000), ("PETST", 46_800), ("PETT", 43_200), ("PGT", 36_000),
    ("PHOT", 46_800), ("PHT", 28_800), ("PKT", 18_000), ("PMDT", -7200), ("PMST", -10_800),
    ("PONT", 39_600), ("PST", -28_800), ("PWT", 32_400), ("PYST", -10_800), ("PYT", -14_400),
    ("RET", 14_400), ("ROTT", -10_800), ("SAMST", 18_000), ("SAMT", 14_400), ("SAST", 7200),
    ("SBT", 39_600), ("SCDT", 46_800), ("SCST", 43_200), ("SCT", 14_400), ("SEST", 3600),
    ("SGT", 28_800), ("SIT", 28_800), ("SRT", -10_800), ("SST", -39_600), ("SYST", 10_800),
    ("SYT", 7200), ("TFT", 18_000), ("THAT", -36_000), ("TJT", 18_000), ("TKT", -36_000),
    ("TMT", 18_000), ("TOT", 46_800), ("TPT", 32_400), ("TRUT", 36_000), ("TVT", 43_200),
    ("TWT", 28_800), ("UYST", -7200), ("UYT", -10_800), ("UZT", 18_000), ("VET", -14_400),
    ("VLAST", 39_600), ("VLAT", 36_000), ("VOST", 21_600), ("VUT", 39_600), ("WAST", 7200),
    ("WAT", 3600), ("WDT", 32_400), ("WEST", 3600), ("WFT", 43_200), ("WIB", 25_200),
    ("WIT", 32_400), ("WITA", 28_800), ("WKST", 18_000), ("WST", 28_800), ("YAKST", 36_000),
    ("YAKT", 32_400), ("YAPT", 36_000), ("YEKST", 21_600), ("YEKT", 18_000),
];

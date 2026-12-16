use crate::LocalTime;

/// 2026-07-28 (a Tuesday) 14:30:45 UTC.
fn tuesday() -> LocalTime {
    LocalTime::utc(1_785_249_045)
}

/// Pattern and the text it makes of [`tuesday`].
const CASES: &[(&str, &str)] = &[
    ("%a %d %b %H:%M", "Tue 28 Jul 14:30"),
    ("%A %B %h", "Tuesday July Jul"),
    ("%Y-%m-%d %T", "2026-07-28 14:30:45"),
    ("%F %R", "2026-07-28 14:30"),
    ("%D|%x|%X", "07/28/26|07/28/26|14:30:45"),
    ("%c", "Tue Jul 28 14:30:45 2026"),
    ("%I:%M %p %P|%r", "02:30 PM pm|02:30:45 PM"),
    ("%e|%k|%l", "28|14| 2"),
    ("%y %C %j", "26 20 209"),
    ("%u %w %U %W %V %G %g", "2 2 30 30 31 2026 26"),
    ("%s", "1785249045"),
    ("%z %Z", "+0000 UTC"),
    ("100%% %n|%t|", "100% \n|\t|"),
];

#[test]
fn test_every_conversion_matches_the_c_library() {
    for (pattern, expected) in CASES {
        assert_eq!(tuesday().format(pattern), *expected, "pattern {pattern}");
    }
}

#[test]
fn test_flags_change_the_padding_and_the_case() {
    let time = LocalTime::utc(1_772_787_845); // 2026-03-06 09:04:05
    assert_eq!(time.format("%-d %-m %-I %-H"), "6 3 9 9");
    assert_eq!(time.format("%_d %_H %0e %0k"), " 6  9 06 09");
    assert_eq!(time.format("%^a %^B %^p"), "FRI MARCH AM");
}

#[test]
fn test_unknown_conversions_and_a_lone_percent_stay_as_written() {
    let time = tuesday();
    assert_eq!(time.format("%Q|%-Q|%E"), "%Q|%-Q|%E");
    assert_eq!(time.format("end %"), "end %");
    assert_eq!(time.format("end %-"), "end %-");
    assert_eq!(time.format(""), "");
    assert_eq!(time.format("héllo %H"), "héllo 14");
}

#[test]
fn test_the_offset_and_the_instant_follow_the_zone() {
    use crate::test_support::{instant, located};
    let time = LocalTime::at_instant(
        instant(1_795_000_000),
        &located("America/Sao_Paulo"),
        crate::Source::Localtime,
    );
    assert_eq!(time.format("%H:%M %z %Z %s"), "08:06 -0300 -03 1795000000");
    let kolkata = LocalTime::at_instant(
        instant(1_795_000_000),
        &located("Asia/Kolkata"),
        crate::Source::Localtime,
    );
    assert_eq!(kolkata.format("%z"), "+0530");
}

/// Unix time and the ISO year, week and the Sunday and Monday week numbers of that day.
const WEEK_EDGES: &[(i64, &str)] = &[
    (1_483_228_800, "2017-01-01 Sun W52/2016 U01 W00"),
    (1_609_459_200, "2021-01-01 Fri W53/2020 U00 W00"),
    (1_735_603_200, "2024-12-31 Tue W01/2025 U52 W53"),
    (1_767_139_200, "2025-12-31 Wed W01/2026 U52 W52"),
];

#[test]
fn test_iso_weeks_cross_the_year_boundary_both_ways() {
    for (seconds, expected) in WEEK_EDGES {
        let text = LocalTime::utc(*seconds).format("%F %a W%V/%G U%U W%W");
        assert_eq!(text, *expected);
    }
}

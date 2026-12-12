//! Period recaps: week, month, year and all-time totals.
//!
//! Strava shows a training log with week/month/year recaps and a yearly
//! "year in review". The maths is simple aggregation, so it lives here with
//! tests instead of in the Android shell. The engine still has no filesystem:
//! the shell sends the stored run records and the reference day, and gets back
//! the totals, the per-sport split, the period bars and the streak.
//!
//! Wire format of the input records (one per run, `|` separated, `,` fields):
//!
//! ```text
//! day,sport,dist_m,time_s,elev_m,effort,cal|day,...
//! ```
//!
//! `day` is an epoch day (days since 1970-01-01, UTC). Weeks start on Monday,
//! which is what Strava and ISO 8601 use.

/// One finished run, as stored by the shell.
#[derive(Clone, Debug, PartialEq)]
pub struct RunRecord {
    pub day: i64,
    pub sport: String,
    pub dist_m: f64,
    pub time_s: f64,
    pub elev_m: f64,
    pub effort: f64,
    pub cal: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Week,
    Month,
    Year,
    All,
}

impl Period {
    pub fn parse(s: &str) -> Period {
        match s {
            "month" => Period::Month,
            "year" => Period::Year,
            "all" => Period::All,
            _ => Period::Week,
        }
    }

    pub fn key(&self) -> &'static str {
        match self {
            Period::Week => "week",
            Period::Month => "month",
            Period::Year => "year",
            Period::All => "all",
        }
    }

    /// Inclusive start, exclusive end, in epoch days.
    pub fn range(&self, ref_day: i64) -> (i64, i64) {
        match self {
            Period::Week => {
                let start = ref_day - monday_index(ref_day);
                (start, start + 7)
            }
            Period::Month => {
                let (y, m, _) = civil_from_days(ref_day);
                let start = days_from_civil(y, m, 1);
                let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
                (start, days_from_civil(ny, nm, 1))
            }
            Period::Year => {
                let (y, _, _) = civil_from_days(ref_day);
                (days_from_civil(y, 1, 1), days_from_civil(y + 1, 1, 1))
            }
            // Everything up to and including the reference day.
            Period::All => (i64::MIN / 2, ref_day + 1),
        }
    }

}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bucket {
    pub label: String,
    pub dist_m: f64,
    pub time_s: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SportSum {
    pub sport: String,
    pub dist_m: f64,
    pub time_s: f64,
    pub runs: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Recap {
    pub period: Period,
    pub label: String,
    pub runs: u32,
    pub dist_m: f64,
    pub time_s: f64,
    pub elev_m: f64,
    pub effort: f64,
    pub cal: f64,
    pub active_days: u32,
    pub longest_m: f64,
    pub longest_sport: String,
    pub prev_runs: u32,
    pub prev_dist_m: f64,
    pub prev_time_s: f64,
    pub streak: u32,
    pub best_week_m: f64,
    pub avg_pace_s: f64,
    pub buckets: Vec<Bucket>,
    pub sports: Vec<SportSum>,
}

impl Default for Period {
    fn default() -> Self {
        Period::Week
    }
}

/// Parse the record list sent by the shell. Bad records are skipped, never
/// guessed: a corrupt line must not invent a run.
pub fn parse_runs(text: &str) -> Vec<RunRecord> {
    let mut out = Vec::new();
    for rec in text.split('|') {
        let f: Vec<&str> = rec.split(',').collect();
        if f.len() < 4 {
            continue;
        }
        let Ok(day) = f[0].trim().parse::<i64>() else {
            continue;
        };
        let sport = if f[1].trim().is_empty() {
            "Run".to_string()
        } else {
            f[1].trim().to_string()
        };
        let num = |i: usize| -> f64 { f.get(i).and_then(|v| v.trim().parse().ok()).unwrap_or(0.0) };
        out.push(RunRecord {
            day,
            sport,
            dist_m: num(2),
            time_s: num(3),
            elev_m: num(4),
            effort: num(5),
            cal: num(6),
        });
    }
    out
}

impl Recap {
    pub fn compute(records: &[RunRecord], period: Period, ref_day: i64) -> Recap {
        let (start, end) = period.range(ref_day);
        let mut r = Recap {
            period,
            label: period_label(period, ref_day),
            ..Default::default()
        };

        let mut days: Vec<i64> = Vec::new();
        for rec in records.iter().filter(|x| x.day >= start && x.day < end) {
            r.runs += 1;
            r.dist_m += rec.dist_m.max(0.0);
            r.time_s += rec.time_s.max(0.0);
            r.elev_m += rec.elev_m.max(0.0);
            r.effort += rec.effort.max(0.0);
            r.cal += rec.cal.max(0.0);
            if !days.contains(&rec.day) {
                days.push(rec.day);
            }
            if rec.dist_m > r.longest_m {
                r.longest_m = rec.dist_m;
                r.longest_sport = rec.sport.clone();
            }
        }
        r.active_days = days.len() as u32;
        r.avg_pace_s = if r.dist_m > 1000.0 {
            r.time_s / (r.dist_m / 1000.0)
        } else {
            0.0
        };

        let (pstart, pend) = previous_range(period, ref_day);
        for rec in records.iter().filter(|x| x.day >= pstart && x.day < pend) {
            r.prev_runs += 1;
            r.prev_dist_m += rec.dist_m.max(0.0);
            r.prev_time_s += rec.time_s.max(0.0);
        }

        r.streak = streak(records, ref_day);
        r.best_week_m = best_week(records);

        // Per-sport totals, biggest first: a ride next to a run would otherwise
        // make the period average pace meaningless.
        let mut sports: Vec<SportSum> = Vec::new();
        for rec in records.iter().filter(|x| x.day >= start && x.day < end) {
            match sports.iter_mut().find(|s| s.sport == rec.sport) {
                Some(s) => {
                    s.dist_m += rec.dist_m.max(0.0);
                    s.time_s += rec.time_s.max(0.0);
                    s.runs += 1;
                }
                None => sports.push(SportSum {
                    sport: rec.sport.clone(),
                    dist_m: rec.dist_m.max(0.0),
                    time_s: rec.time_s.max(0.0),
                    runs: 1,
                }),
            }
        }
        sports.sort_by(|a, b| b.dist_m.partial_cmp(&a.dist_m).unwrap_or(std::cmp::Ordering::Equal));
        r.sports = sports;

        r.buckets = buckets(records, period, ref_day);
        r
    }

    /// Flat protocol records, one per line. Numbers only: the shell formats.
    pub fn encode(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "recap|period={};label={};runs={};dist={:.0};time={:.0};elev={:.0};effort={:.0};cal={:.0};days={};active={};longest={:.0};longest_sport={};prev_runs={};prev_dist={:.0};prev_time={:.0};streak={};best_week={:.0};pace={:.0}\n",
            self.period.key(),
            self.label.replace(';', " "),
            self.runs,
            self.dist_m,
            self.time_s,
            self.elev_m,
            self.effort,
            self.cal,
            self.period.range(0).1.saturating_sub(self.period.range(0).0),
            self.active_days,
            self.longest_m,
            self.longest_sport.replace(';', " "),
            self.prev_runs,
            self.prev_dist_m,
            self.prev_time_s,
            self.streak,
            self.best_week_m,
            self.avg_pace_s
        ));
        for s in &self.sports {
            out.push_str(&format!(
                "sport|{};{:.0};{:.0};{}\n",
                s.sport.replace(';', " "),
                s.dist_m,
                s.time_s,
                s.runs
            ));
        }
        for b in &self.buckets {
            out.push_str(&format!(
                "bar|{};{:.0};{:.0}\n",
                b.label.replace(';', " "),
                b.dist_m,
                b.time_s
            ));
        }
        out
    }
}

fn previous_range(period: Period, ref_day: i64) -> (i64, i64) {
    let (start, _) = period.range(ref_day);
    match period {
        Period::Week => (start - 7, start),
        Period::Month => {
            let (y, m, _) = civil_from_days(start);
            let (py, pm) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
            (days_from_civil(py, pm, 1), start)
        }
        Period::Year => (days_from_civil(year_of(start) - 1, 1, 1), start),
        Period::All => (start, start),
    }
}

fn period_label(period: Period, ref_day: i64) -> String {
    let (y, m, d) = civil_from_days(ref_day);
    match period {
        Period::Week => {
            let start = ref_day - monday_index(ref_day);
            let (_, sm, sd) = civil_from_days(start);
            let (_, em, ed) = civil_from_days(start + 6);
            if sm == em {
                format!("{} {}-{}, {}", month_name(sm), sd, ed, y)
            } else {
                format!("{} {}-{} {}, {}", month_name(sm), sd, month_name(em), ed, y)
            }
        }
        Period::Month => format!("{} {}", month_name(m), y),
        Period::Year => format!("{y}"),
        Period::All => "All time".to_string(),
    }
}

fn buckets(records: &[RunRecord], period: Period, ref_day: i64) -> Vec<Bucket> {
    let (start, end) = period.range(ref_day);
    let mut labels: Vec<String> = Vec::new();
    let mut starts: Vec<i64> = Vec::new();
    let mut ends: Vec<i64> = Vec::new();

    match period {
        Period::Week => {
            for i in 0..7 {
                labels.push(weekday_name(i).to_string());
                starts.push(start + i);
                ends.push(start + i + 1);
            }
        }
        Period::Month => {
            let weeks = ((end - start) + 6) / 7;
            for i in 0..weeks {
                labels.push(format!("W{}", i + 1));
                starts.push(start + i * 7);
                ends.push((start + i * 7 + 7).min(end));
            }
        }
        Period::Year => {
            let y = year_of(ref_day);
            for m in 1..=12 {
                labels.push(month_name(m).to_string());
                starts.push(days_from_civil(y, m, 1));
                ends.push(if m == 12 {
                    days_from_civil(y + 1, 1, 1)
                } else {
                    days_from_civil(y, m + 1, 1)
                });
            }
        }
        Period::All => {
            let (y, m, _) = civil_from_days(ref_day);
            let mut ym = (y, m);
            for _ in 0..12 {
                let (yy, mm) = ym;
                labels.push(format!("{} {}", short_month(mm), yy));
                starts.push(days_from_civil(yy, mm, 1));
                ends.push(if mm == 12 {
                    days_from_civil(yy + 1, 1, 1)
                } else {
                    days_from_civil(yy, mm + 1, 1)
                });
                ym = if mm == 1 { (yy - 1, 12) } else { (yy, mm - 1) };
            }
            labels.reverse();
            starts.reverse();
            ends.reverse();
        }
    }

    let mut out: Vec<Bucket> = labels
        .into_iter()
        .map(|label| Bucket {
            label,
            dist_m: 0.0,
            time_s: 0.0,
        })
        .collect();
    for rec in records {
        for i in 0..out.len() {
            if rec.day >= starts[i] && rec.day < ends[i] {
                out[i].dist_m += rec.dist_m.max(0.0);
                out[i].time_s += rec.time_s.max(0.0);
                break;
            }
        }
    }
    out
}

/// Consecutive days with a run, ending today (or yesterday, so a streak is
/// not reported as zero before today's run).
pub fn streak(records: &[RunRecord], ref_day: i64) -> u32 {
    let mut days: Vec<i64> = records.iter().map(|r| r.day).collect();
    days.sort_unstable();
    days.dedup();
    let mut day = if days.contains(&ref_day) {
        ref_day
    } else {
        ref_day - 1
    };
    let mut n = 0;
    while days.contains(&day) {
        n += 1;
        day -= 1;
    }
    n
}

/// Longest 7 consecutive days anywhere in the history.
pub fn best_week(records: &[RunRecord]) -> f64 {
    if records.is_empty() {
        return 0.0;
    }
    let mut by_day: Vec<(i64, f64)> = records.iter().map(|r| (r.day, r.dist_m.max(0.0))).collect();
    by_day.sort_by_key(|(d, _)| *d);
    let mut best: f64 = 0.0;
    for (i, (day, _)) in by_day.iter().enumerate() {
        let window: f64 = by_day[i..]
            .iter()
            .take_while(|(d, _)| *d < day + 7)
            .map(|(_, v)| *v)
            .sum();
        if window > best {
            best = window;
        }
    }
    best
}

// ---- calendar arithmetic (Howard Hinnant's civil algorithms) ----

/// Epoch day -> (year, month, day). Valid for the whole app lifetime.
pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if m <= 2 { y + 1 } else { y } as i32,
        m as u32,
        d as u32,
    )
}

pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y as i64 - 1 } else { y as i64 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// 0 = Monday .. 6 = Sunday.
pub fn monday_index(day: i64) -> i64 {
    (day + 3).rem_euclid(7)
}

fn year_of(day: i64) -> i32 {
    civil_from_days(day).0
}

fn month_name(m: u32) -> &'static str {
    const NAMES: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    NAMES[(m.clamp(1, 12) - 1) as usize]
}

fn short_month(m: u32) -> &'static str {
    const NAMES: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    NAMES[(m.clamp(1, 12) - 1) as usize]
}

fn weekday_name(i: i64) -> &'static str {
    const NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    NAMES[(i.rem_euclid(7)) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(day: i64, sport: &str, km: f64, minutes: f64) -> RunRecord {
        RunRecord {
            day,
            sport: sport.to_string(),
            dist_m: km * 1000.0,
            time_s: minutes * 60.0,
            elev_m: 10.0,
            effort: 40.0,
            cal: 300.0,
        }
    }

    #[test]
    fn civil_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2026, 12, 12), 20_799);
        for day in [-10, 0, 1, 20_799, 21_000] {
            let (y, m, d) = civil_from_days(day);
            assert_eq!(days_from_civil(y, m, d), day);
        }
    }

    #[test]
    fn week_starts_on_monday() {
        // 2026-12-12 is a Saturday.
        assert_eq!(monday_index(20_799), 5);
        let (s, e) = Period::Week.range(20_799);
        assert_eq!((e - s), 7);
        assert_eq!(s, 20_794);
        assert_eq!(civil_from_days(s), (2026, 12, 7));
    }

    #[test]
    fn week_recap_counts_only_this_week() {
        let records = vec![
            run(20_793, "Run", 5.0, 25.0),  // previous week
            run(20_794, "Run", 10.0, 50.0), // Monday
            run(20_799, "Run", 5.0, 30.0),  // Saturday
            run(20_799, "Ride", 20.0, 60.0),
        ];
        let r = Recap::compute(&records, Period::Week, 20_799);
        assert_eq!(r.runs, 3);
        assert!((r.dist_m - 35_000.0).abs() < 0.5);
        assert_eq!(r.active_days, 2);
        assert_eq!(r.prev_runs, 1);
        assert!((r.prev_dist_m - 5_000.0).abs() < 0.5);
        assert_eq!(r.longest_sport, "Ride");
        assert_eq!(r.sports.len(), 2);
        assert_eq!(r.sports[0].sport, "Ride");
        assert_eq!(r.buckets.len(), 7);
        assert!((r.buckets[0].dist_m - 10_000.0).abs() < 0.5);
        assert!((r.buckets[5].dist_m - 25_000.0).abs() < 0.5);
    }

    #[test]
    fn month_and_year_ranges_do_not_overlap() {
        let records = vec![
            run(20_700, "Run", 5.0, 25.0),  // Nov
            run(20_798, "Run", 10.0, 50.0), // Dec
        ];
        let m = Recap::compute(&records, Period::Month, 20_799);
        assert_eq!(m.runs, 1);
        assert_eq!(m.buckets.len(), 5);
        let y = Recap::compute(&records, Period::Year, 20_799);
        assert_eq!(y.runs, 2);
        assert_eq!(y.buckets.len(), 12);
        assert!((y.buckets[11].dist_m - 10_000.0).abs() < 0.5);
    }

    #[test]
    fn all_time_uses_twelve_month_bars() {
        let records = vec![run(20_798, "Run", 10.0, 50.0)];
        let a = Recap::compute(&records, Period::All, 20_799);
        assert_eq!(a.runs, 1);
        assert_eq!(a.buckets.len(), 12);
        assert_eq!(a.buckets[11].label, "Dec 2026");
        assert!((a.buckets[11].dist_m - 10_000.0).abs() < 0.5);
    }

    #[test]
    fn streak_counts_back_from_today_or_yesterday() {
        let records = vec![
            run(20_797, "Run", 5.0, 25.0),
            run(20_798, "Run", 5.0, 25.0),
            run(20_799, "Run", 5.0, 25.0),
        ];
        assert_eq!(streak(&records, 20_799), 3);
        assert_eq!(streak(&records, 20_800), 3);
        assert_eq!(streak(&records, 20_802), 0);
    }

    #[test]
    fn best_week_is_a_rolling_seven_days() {
        let records = vec![
            run(20_794, "Run", 10.0, 50.0),
            run(20_799, "Run", 10.0, 50.0),
            run(20_800, "Run", 10.0, 50.0),
        ];
        assert!((best_week(&records) - 30_000.0).abs() < 0.5);
    }

    #[test]
    fn parse_skips_bad_records() {
        let text = "20798,Run,10000,3000,100,40,300|bad|20799,Ride,20000,3600,50,60,400";
        let r = parse_runs(text);
        assert_eq!(r.len(), 2);
        assert_eq!(r[1].sport, "Ride");
        assert!((r[1].dist_m - 20_000.0).abs() < 0.5);
    }

    #[test]
    fn encode_is_flat_and_parseable() {
        let records = vec![run(20_798, "Run", 10.0, 50.0)];
        let out = Recap::compute(&records, Period::Week, 20_799).encode();
        assert!(out.starts_with("recap|"));
        assert!(out.contains("runs=1;"));
        assert!(out.contains("dist=10000;"));
        assert!(out.contains("\nsport|Run;"));
        assert!(out.contains("\nbar|"));
    }
}

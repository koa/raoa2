//! The results of a driving competition as the viewer keeps them in the album (`Album.timescoring`: the files of
//! timescoring, see `TimescoringService`), merged to one list of starters per class.

use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// One result of a part of the competition: points as the source writes them and the place.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Score {
    pub points: String,
    pub place: Option<i64>,
    /// `finished` normally; anything else (`eliminated`, `withdrawn`, …) is shown instead of the place
    pub status: Option<String>,
}

/// One obstacle of the marathon of a driver: the moment the result was entered (about the end of the run through the
/// obstacle) and how long the run took. This is the best clue where a driver is on the photos.
#[derive(Clone, Debug, PartialEq)]
pub struct Obstacle {
    pub number: String,
    /// milliseconds since 1970
    pub at: i64,
    pub seconds: Option<f64>,
}

/// A moment as milliseconds since 1970, `estimated` when it was computed and not given by the source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start {
    pub at: i64,
    pub estimated: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Starter {
    pub number: String,
    pub name: String,
    pub country: String,
    pub horses: String,
    pub start_time: Option<String>,
    /// the start of the dressage test with its date (`volgorde` of the source), milliseconds since 1970
    pub dressage_start: Option<i64>,
    pub obstacles: Vec<Obstacle>,
    /// the start in the cones: given for the drivers of a team, for the others computed from the order of the start
    pub cones_start: Option<Start>,
    /// place in the start order of the cones (`volgorde`)
    pub cones_order: Option<i64>,
    pub dressage: Option<Score>,
    pub marathon: Option<Score>,
    pub cones: Option<Score>,
    pub total: Option<Score>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Class {
    pub name: String,
    pub starters: Vec<Starter>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Results {
    pub event: String,
    pub fetched_at: Option<String>,
    pub classes: Vec<Class>,
}

impl Results {
    pub fn has_dressage(&self) -> bool {
        self.any(|s| s.dressage.is_some())
    }
    pub fn has_marathon(&self) -> bool {
        self.any(|s| s.marathon.is_some())
    }
    pub fn has_cones(&self) -> bool {
        self.any(|s| s.cones.is_some())
    }
    fn any(&self, f: impl Fn(&Starter) -> bool) -> bool {
        self.classes.iter().flat_map(|c| &c.starters).any(f)
    }
}

/// A text of the source: strings as they are, numbers written out (the source mixes both).
fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn field(value: &Value, name: &str) -> String {
    value.get(name).and_then(text).unwrap_or_default()
}

fn place(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// Two decimals at most, without trailing zeros of a longer number (`97.06`, `15.4`, `0`).
fn points(value: &Value) -> Option<String> {
    let number = match value {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().parse().ok()?,
        _ => return None,
    };
    let text = format!("{number:.2}");
    Some(text.trim_end_matches('0').trim_end_matches('.').to_string())
}

/// A time of the source (`2025-09-18T17:30:00.000+02:00`) as milliseconds since 1970.
fn millis(text: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|t| t.timestamp_millis())
}

/// The obstacles of a driver in the order of the obstacle numbers (`obstacle_results`, entries without a time are left out).
fn obstacles(item: &Value) -> Vec<Obstacle> {
    let mut list: Vec<Obstacle> = item
        .get("obstacle_results")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(number, o)| {
            let at = o.get("created_at").and_then(Value::as_str).and_then(millis)?;
            let seconds = o.get("time").and_then(|t| match t {
                Value::Number(n) => n.as_f64(),
                Value::String(s) => s.trim().parse().ok(),
                _ => None,
            });
            Some(Obstacle {
                number: number.clone(),
                at,
                seconds,
            })
        })
        .collect();
    list.sort_by_key(|o| o.number.parse::<u32>().unwrap_or(u32::MAX));
    list
}

/// The start of every driver that the team results name for one part (`Dressage`, `Marathon`, `Cones`): by number.
fn team_starts(parts: &Value, part: &str) -> HashMap<String, i64> {
    let mut starts = HashMap::new();
    let teams = parts
        .pointer(&format!("/{part}/end_team_results"))
        .and_then(Value::as_object);
    for team_class in teams.into_iter().flat_map(|t| t.values()) {
        let list = team_class.get("results").and_then(Value::as_array);
        for driver in list
            .into_iter()
            .flatten()
            .flat_map(|team| team.get("drivers").and_then(Value::as_array).into_iter().flatten())
        {
            let Some(number) = driver.get("nr").and_then(text) else {
                continue;
            };
            for result in driver.get("results").and_then(Value::as_array).into_iter().flatten() {
                if result.get("competition").and_then(Value::as_str) == Some(part) {
                    if let Some(at) = result.get("start_time").and_then(Value::as_str).and_then(millis) {
                        starts.insert(number.clone(), at);
                    }
                }
            }
        }
    }
    starts
}

/// The start of the driver with this place in the start order, between the known ones of the class (the drivers start
/// at a fixed distance, 4 minutes in the data seen); beyond the first or last known one it goes on with the distance of
/// the two nearest. At least two known starts are needed, otherwise nothing is guessed.
fn estimate(anchors: &[(i64, i64)], order: i64) -> Option<i64> {
    if anchors.len() < 2 {
        return None;
    }
    let after = anchors.partition_point(|a| a.0 <= order);
    let (a, b) = match after {
        0 => (anchors[0], anchors[1]),
        n if n == anchors.len() => (anchors[n - 2], anchors[n - 1]),
        n => (anchors[n - 1], anchors[n]),
    };
    let per_place = (b.1 - a.1) as f64 / (b.0 - a.0) as f64;
    // starts that go backwards or stand still are no schedule
    (per_place > 0.0).then(|| a.1 + ((order - a.0) as f64 * per_place).round() as i64)
}

fn key(class: &str, number: &str) -> (String, String) {
    (class.to_string(), number.to_string())
}

fn status(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|s| *s != "finished")
        .map(str::to_string)
}

/// Why the stored document cannot be read. The text is made when it is shown.
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("{0}")]
    Json(serde_json::Error),
    #[error("Keine Ergebnisse im Album")]
    NoResults,
}

/// Reads the stored document (`{"event":…,"fetchedAt":…,"parts":{"Dressage":…,"Marathon":…,"Cones":…}}`).
pub fn parse(json: &str) -> Result<Results, ParseError> {
    let root: Value = serde_json::from_str(json).map_err(ParseError::Json)?;
    let parts = root.get("parts").ok_or(ParseError::NoResults)?;
    let mut order: Vec<String> = Vec::new();
    let mut starters: HashMap<(String, String), Starter> = HashMap::new();
    let entry = |class: &str, number: &str, order: &mut Vec<String>| -> (String, String) {
        if !order.iter().any(|c| c == class) {
            order.push(class.to_string());
        }
        key(class, number)
    };
    let base = |item: &Value, starter: &mut Starter| {
        if starter.name.is_empty() {
            starter.name = field(item, "naam");
            starter.country = field(item, "land");
            starter.horses = field(item, "horses");
            starter.number = field(item, "nummer");
        }
    };
    if let Some(classes) = parts.pointer("/Dressage/results").and_then(Value::as_object) {
        for (class, content) in classes {
            for item in content.get("results").and_then(Value::as_array).into_iter().flatten() {
                let number = field(item, "nummer");
                let k = entry(class, &number, &mut order);
                let starter = starters.entry(k).or_default();
                base(item, starter);
                starter.start_time = item.get("start_time").and_then(text);
                starter.dressage_start = item.get("volgorde").and_then(Value::as_str).and_then(millis);
                starter.dressage = Some(Score {
                    points: item.get("strafpunten").and_then(points).unwrap_or_default(),
                    place: item.get("place").and_then(place),
                    status: status(item.get("status")),
                });
            }
        }
    }
    for item in parts
        .pointer("/Marathon/rijders")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let (class, number) = (field(item, "rubriek"), field(item, "nummer"));
        let k = entry(&class, &number, &mut order);
        let starter = starters.entry(k).or_default();
        base(item, starter);
        starter.obstacles = obstacles(item);
        let total = item.get("total");
        let marathon = total.and_then(|t| t.get("marathon")).and_then(points).or_else(|| {
            item.get("strafpunten")
                .and_then(points)
                .and_then(|p| p.parse::<f64>().ok())
                .map(|p| format!("{:.2}", p / 100.0))
        });
        starter.marathon = Some(Score {
            points: marathon.unwrap_or_default(),
            place: total
                .and_then(|t| t.get("marathon_place"))
                .and_then(place)
                .or_else(|| item.get("plaats").and_then(place)),
            status: status(total.and_then(|t| t.get("status"))),
        });
        // after the marathon the total is dressage and marathon, the cones come on top (see below)
        if let Some(t) = total.and_then(|t| t.get("total")).and_then(points) {
            starter.total = Some(Score {
                points: t,
                place: total.and_then(|t| t.get("total_place")).and_then(place),
                status: status(total.and_then(|t| t.get("total_status"))),
            });
        }
    }
    // the file is a list of starters, newer ones put it under "results"
    let cones = parts
        .get("Cones")
        .and_then(|c| c.as_array().or_else(|| c.get("results").and_then(Value::as_array)));
    for item in cones.into_iter().flatten().filter(|i| i.get("nummer").is_some()) {
        let (class, number) = (field(item, "rubriek"), field(item, "nummer"));
        let k = entry(&class, &number, &mut order);
        let starter = starters.entry(k).or_default();
        base(item, starter);
        starter.cones_order = item.get("volgorde").and_then(place);
        starter.cones = Some(Score {
            points: item.get("cones").and_then(points).unwrap_or_default(),
            place: item.get("place_cones").and_then(place),
            status: status(item.get("start_status")),
        });
        // the total of the cones is the final result (all parts together)
        if let Some(t) = item.get("total").and_then(points) {
            starter.total = Some(Score {
                points: t,
                place: item.get("place_total").and_then(place),
                status: status(item.get("total_status")),
            });
        }
    }
    // the start in the cones: the teams of the event carry the start of every part for their drivers
    let known = team_starts(parts, "Cones");
    for ((_, number), starter) in starters.iter_mut() {
        starter.cones_start = known.get(number).map(|at| Start {
            at: *at,
            estimated: false,
        });
    }
    let mut classes_seen: Vec<String> = starters.keys().map(|(c, _)| c.clone()).collect();
    classes_seen.sort();
    classes_seen.dedup();
    for class in classes_seen {
        // (order, start) of the drivers whose start is known, by order
        let mut anchors: Vec<(i64, i64)> = starters
            .iter()
            .filter(|((c, _), _)| *c == class)
            .filter_map(|(_, s)| Some((s.cones_order?, s.cones_start.filter(|st| !st.estimated)?.at)))
            .collect();
        anchors.sort();
        anchors.dedup_by_key(|a| a.0);
        for ((c, _), starter) in starters.iter_mut() {
            if *c == class && starter.cones_start.is_none() {
                starter.cones_start = starter
                    .cones_order
                    .and_then(|order| estimate(&anchors, order))
                    .map(|at| Start { at, estimated: true });
            }
        }
    }
    let mut by_class: BTreeMap<String, Vec<Starter>> = BTreeMap::new();
    for ((class, _), starter) in starters {
        by_class.entry(class).or_default().push(starter);
    }
    let classes = order
        .into_iter()
        .filter_map(|name| {
            let mut starters = by_class.remove(&name)?;
            starters.sort_by_key(sort_key);
            fill_places(&mut starters);
            Some(Class { name, starters })
        })
        .collect();
    Ok(Results {
        event: root
            .get("event")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        fetched_at: root.get("fetchedAt").and_then(Value::as_str).map(str::to_string),
        classes,
    })
}

fn cents(score: &Option<Score>) -> Option<i64> {
    score
        .as_ref()
        .and_then(|s| s.points.parse::<f64>().ok())
        .map(|p| (p * 100.0).round() as i64)
}

/// Best placed first (final, then marathon, then dressage place); without a place by the points of the final result
/// (fewer is better), starters that did not finish at the end, at last by number.
fn sort_key(starter: &Starter) -> (bool, i64, i64, i64, i64) {
    let place = |s: &Option<Score>| s.as_ref().and_then(|s| s.place).unwrap_or(i64::MAX);
    let out = starter.total.as_ref().is_some_and(|t| t.status.is_some());
    (
        out,
        place(&starter.total),
        cents(&starter.total).unwrap_or(i64::MAX),
        place(&starter.marathon).min(place(&starter.dressage)),
        starter.number.parse().unwrap_or(i64::MAX),
    )
}

/// Older files carry no place for the final result: it is the position by points (the same points share a place).
fn fill_places(starters: &mut [Starter]) {
    if starters
        .iter()
        .any(|s| s.total.as_ref().is_some_and(|t| t.place.is_some()))
    {
        return;
    }
    let mut previous: Option<(i64, i64)> = None;
    let mut position = 0;
    for starter in starters.iter_mut() {
        let Some(points) = cents(&starter.total) else { continue };
        if starter.total.as_ref().is_some_and(|t| t.status.is_some()) {
            continue;
        }
        position += 1;
        let place = match previous {
            Some((p, place)) if p == points => place,
            _ => position,
        };
        previous = Some((points, place));
        if let Some(total) = starter.total.as_mut() {
            total.place = Some(place);
        }
    }
}

/// `BÜTIKOFER Vera`, `*Vera Bütikofer`: lower case, without accents and the marker, the words in a fixed order.
pub fn normalize(name: &str) -> Vec<String> {
    let mut words: Vec<String> = name
        .chars()
        .flat_map(|c| match c {
            'ä' | 'à' | 'á' | 'â' | 'ã' | 'å' | 'Ä' | 'À' | 'Á' | 'Â' | 'Ã' | 'Å' => {
                "a".chars().collect::<Vec<_>>()
            }
            'ö' | 'ò' | 'ó' | 'ô' | 'õ' | 'ø' | 'Ö' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ø' => vec!['o'],
            'ü' | 'ù' | 'ú' | 'û' | 'Ü' | 'Ù' | 'Ú' | 'Û' => vec!['u'],
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => vec!['e'],
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => vec!['i'],
            'ç' | 'Ç' => vec!['c'],
            'ñ' | 'Ñ' => vec!['n'],
            'ß' => vec!['s', 's'],
            '*' | ',' | '.' => vec![' '],
            other => other.to_lowercase().collect(),
        })
        .collect::<String>()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    words.sort();
    words
}

/// The names of the label of a group (separated by `;`) in the form that `normalize` gives.
pub fn known_names(label: &str) -> Vec<Vec<String>> {
    label.split(';').map(normalize).filter(|n| !n.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"{"event":"FRA/X.20250917.20250921","fetchedAt":"2025-09-19T10:00:00Z","parts":{
      "Dressage":{"results":{"Pony Single":{"results":[
        {"naam":"*BÜTIKOFER Vera","nummer":37,"land":"SUI","horses":"B: MC QUEEN","strafpunten":"42.92","place":1,"status":"finished","start_time":"17:30"},
        {"naam":"MADSEN Annette","nummer":10,"land":"DEN","horses":"B: KYRUS","strafpunten":"50","place":2,"status":"withdrawn"}]}}},
      "Marathon":{"rijders":[
        {"nummer":"37","naam":"*BÜTIKOFER Vera","land":"SUI","horses":"B: MC QUEEN","rubriek":"Pony Single","strafpunten":"9000","plaats":3,
         "total":{"marathon":"90.5","marathon_place":2,"total":"133.42","total_place":1,"status":"finished","total_status":"finished"}}]},
      "Cones":{"results":[
        {"nummer":"37","naam":"*BÜTIKOFER Vera","land":"SUI","rubriek":"Pony Single","cones":15.4,"place_cones":4,"total":148.82,"place_total":2,"total_status":"finished","start_status":"finished"},
        {"nummer":"10","naam":"MADSEN Annette","land":"DEN","rubriek":"Pony Single","cones":null,"total":null,"place_total":null,"start_status":"finished"}]}}}"#;

    #[test]
    fn estimates_the_start_between_known_ones() {
        let m = 60_000;
        let anchors = [(9, 100 * m), (23, 156 * m), (26, 168 * m)];
        assert_eq!(estimate(&anchors, 10), Some(104 * m));
        assert_eq!(estimate(&anchors, 24), Some(160 * m));
        // before the first and after the last: the distance of the two nearest
        assert_eq!(estimate(&anchors, 7), Some(92 * m));
        assert_eq!(estimate(&anchors, 28), Some(176 * m));
        // one known start is no basis, nor a schedule that runs backwards
        assert_eq!(estimate(&[(9, 100 * m)], 10), None);
        assert_eq!(estimate(&[(9, 100 * m), (10, 90 * m)], 12), None);
    }

    #[test]
    fn takes_the_cones_start_of_teams_and_computes_the_rest() {
        let doc = r#"{"parts":{"Cones":{
          "results":[
            {"nummer":"1","naam":"A","rubriek":"Pony Single","volgorde":"0","start_status":"finished"},
            {"nummer":"2","naam":"B","rubriek":"Pony Single","volgorde":"1","start_status":"finished"},
            {"nummer":"3","naam":"C","rubriek":"Pony Single","volgorde":"2","start_status":"finished"},
            {"nummer":"4","naam":"D","rubriek":"Pony Single","volgorde":"3","start_status":"finished"}],
          "end_team_results":{"0":{"results":[{"drivers":[
            {"nr":1,"name":"A","results":[
              {"competition":"Dressage","start_time":"2025-09-18T17:10:00.000+02:00"},
              {"competition":"Cones","start_time":"2025-09-21T11:00:00.000+02:00"}]},
            {"nr":4,"name":"D","results":[{"competition":"Cones","start_time":"2025-09-21T11:12:00.000+02:00"}]}]}]}}}}}"#;
        let results = parse(doc).unwrap();
        let by = |n: &str| {
            results.classes[0]
                .starters
                .iter()
                .find(|s| s.number == n)
                .unwrap()
                .cones_start
        };
        let eleven = millis("2025-09-21T11:00:00.000+02:00").unwrap();
        // given: the cones, not the dressage of the same driver
        assert_eq!(
            by("1"),
            Some(Start {
                at: eleven,
                estimated: false
            })
        );
        assert_eq!(
            by("4"),
            Some(Start {
                at: eleven + 12 * 60_000,
                estimated: false
            })
        );
        // computed between the two known ones: 4 minutes per place
        assert_eq!(
            by("2"),
            Some(Start {
                at: eleven + 4 * 60_000,
                estimated: true
            })
        );
        assert_eq!(
            by("3"),
            Some(Start {
                at: eleven + 8 * 60_000,
                estimated: true
            })
        );
    }

    #[test]
    fn reads_the_start_times() {
        let doc = r#"{"parts":{
          "Dressage":{"results":{"Pony Single":{"results":[
            {"naam":"A B","nummer":1,"volgorde":"2025-09-18T17:30:00.000+02:00","start_time":"17:30","strafpunten":"40","place":1,"status":"finished"}]}}},
          "Marathon":{"rijders":[
            {"nummer":"1","naam":"A B","rubriek":"Pony Single","strafpunten":"100","plaats":1,"obstacle_results":{
              "10":{"time":"41.5","created_at":"2025-09-20T10:20:00.000+02:00"},
              "2":{"time":"50","created_at":"2025-09-20T10:14:30.000+02:00"},
              "3":{"time":null,"created_at":null}}}]}}}"#;
        let results = parse(doc).unwrap();
        let s = &results.classes[0].starters[0];
        // 17:30 at +02:00 is 15:30 UTC
        assert_eq!(s.dressage_start, Some(1_758_209_400_000));
        // the obstacles by number (not by text), the one without a time is left out
        assert_eq!(
            s.obstacles.iter().map(|o| o.number.as_str()).collect::<Vec<_>>(),
            ["2", "10"]
        );
        assert_eq!(s.obstacles[0].seconds, Some(50.0));
        assert_eq!(s.obstacles[1].at - s.obstacles[0].at, 330_000);
    }

    #[test]
    fn merges_the_parts_of_a_starter() {
        let results = parse(DOC).unwrap();
        assert_eq!(results.classes.len(), 1);
        let vera = &results.classes[0].starters[0];
        assert_eq!(vera.name, "*BÜTIKOFER Vera");
        assert_eq!(vera.number, "37");
        assert_eq!(vera.dressage.as_ref().unwrap().points, "42.92");
        assert_eq!(vera.marathon.as_ref().unwrap().points, "90.5");
        assert_eq!(vera.marathon.as_ref().unwrap().place, Some(2));
        assert_eq!(vera.cones.as_ref().unwrap().points, "15.4");
        // the final result is the total of the cones, not the one after the marathon
        assert_eq!(vera.total.as_ref().unwrap().points, "148.82");
        assert_eq!(vera.total.as_ref().unwrap().place, Some(2));
        assert!(results.has_dressage() && results.has_marathon() && results.has_cones());
    }

    #[test]
    fn keeps_the_status_and_sorts_by_place() {
        let results = parse(DOC).unwrap();
        let starters = &results.classes[0].starters;
        assert_eq!(starters[1].name, "MADSEN Annette");
        assert_eq!(
            starters[1].dressage.as_ref().unwrap().status.as_deref(),
            Some("withdrawn")
        );
        assert_eq!(starters[1].total, None);
    }

    #[test]
    fn marathon_only_without_total_object() {
        let json = r#"{"parts":{"Marathon":{"rijders":[{"nummer":"1","naam":"A B","rubriek":"C","strafpunten":"6247","plaats":3}]}}}"#;
        let starter = &parse(json).unwrap().classes[0].starters[0];
        assert_eq!(starter.marathon.as_ref().unwrap().points, "62.47");
        assert_eq!(starter.marathon.as_ref().unwrap().place, Some(3));
        assert!(starter.dressage.is_none());
    }

    #[test]
    fn old_files_have_cones_as_list_and_no_places() {
        let json = r#"{"parts":{"Cones":[
          {"nummer":"2","naam":"B B","rubriek":"C","cones":3,"total":120.5,"total_status":"finished"},
          {"nummer":"1","naam":"A A","rubriek":"C","cones":4,"total":110.25,"total_status":"finished"},
          {"nummer":"3","naam":"C C","rubriek":"C","cones":4,"total":110.25,"total_status":"finished"},
          {"nummer":"4","naam":"D D","rubriek":"C","cones":null,"total":90,"total_status":"eliminated"}]}}"#;
        let starters = &parse(json).unwrap().classes[0].starters;
        let names: Vec<_> = starters
            .iter()
            .map(|s| (s.name.as_str(), s.total.as_ref().and_then(|t| t.place)))
            .collect();
        assert_eq!(
            names,
            [("A A", Some(1)), ("C C", Some(1)), ("B B", Some(3)), ("D D", None)]
        );
    }

    #[test]
    fn names_match_in_any_order_and_spelling() {
        assert_eq!(normalize("*BÜTIKOFER Vera"), normalize("Vera Bütikofer"));
        assert_eq!(normalize("SJÖDIN Lida"), normalize("lida sjodin"));
        assert_ne!(normalize("MADSEN Annette"), normalize("MADSEN Anna"));
        assert_eq!(known_names("A B; ; Vera Bütikofer").len(), 2);
    }
}

#[cfg(test)]
mod real_data {
    use super::*;

    /// Reads real events when `RAOA_TIMESCORING_DIR` points at stored documents (`*.json`); otherwise nothing to do.
    #[test]
    fn real_events_parse() {
        let Ok(dir) = std::env::var("RAOA_TIMESCORING_DIR") else {
            return;
        };
        for file in std::fs::read_dir(dir).unwrap() {
            let path = file.unwrap().path();
            let results = parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
            println!("{}: {} classes", path.display(), results.classes.len());
            for class in &results.classes {
                let with_total = class.starters.iter().filter(|s| s.total.is_some()).count();
                let exact = class
                    .starters
                    .iter()
                    .filter(|s| s.cones_start.is_some_and(|c| !c.estimated))
                    .count();
                let guessed = class
                    .starters
                    .iter()
                    .filter(|s| s.cones_start.is_some_and(|c| c.estimated))
                    .count();
                let dressage = class.starters.iter().filter(|s| s.dressage_start.is_some()).count();
                println!(
                    "  {}: cones start exact={exact} computed={guessed} dressage start={dressage}",
                    class.name
                );
                println!(
                    "  {} starters={} with_total={} first={:?}",
                    class.name,
                    class.starters.len(),
                    with_total,
                    class.starters.first().map(|s| (&s.name, &s.total))
                );
            }
            assert!(!results.classes.is_empty());
        }
    }
}

pub mod date_time_formatter {
    use chrono::{DateTime, NaiveDateTime, Utc};
    use serde::{self, Deserialize, Deserializer, Serializer};

    const FORMAT: &str = "%Y-%m-%dT%H:%M:%S%.3fZ";

    // The signature of a serialize_with function must follow the pattern:
    //
    //    fn serialize<S>(&T, S) -> Result<S::Ok, S::Error>
    //    where
    //        S: Serializer
    //
    // although it may also be generic over the input types T.
    pub fn serialize<S>(date: &DateTime<Utc>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let s = format!("{}", date.format(FORMAT));
        serializer.serialize_str(&s)
    }

    // The signature of a deserialize_with function must follow the pattern:
    //
    //    fn deserialize<'de, D>(D) -> Result<T, D::Error>
    //    where
    //        D: Deserializer<'de>
    //
    // although it may also be generic over the output types T.
    pub fn deserialize<'de, D>(deserializer: D) -> Result<DateTime<Utc>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        // the server leaves out zero fractions and may send an offset instead of Z
        if let Ok(dt) = DateTime::parse_from_rfc3339(&s) {
            return Ok(dt.with_timezone(&Utc));
        }
        let dt = NaiveDateTime::parse_from_str(&s, FORMAT).map_err(serde::de::Error::custom)?;
        Ok(DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc))
    }
    #[cfg(test)]
    mod test {
        use crate::serde::date_time_formatter::FORMAT;
        use chrono::NaiveDateTime;

        #[test]
        fn test_parse_date() {
            NaiveDateTime::parse_from_str("2013-09-14T11:47:04.000Z", FORMAT).unwrap();
        }
        #[test]
        fn the_server_may_leave_out_the_fraction() {
            #[derive(serde::Deserialize)]
            struct Wrapper(#[serde(with = "super")] chrono::DateTime<chrono::Utc>);
            let plain: Wrapper = serde_json::from_str("\"2026-03-01T00:00:00Z\"").unwrap();
            let offset: Wrapper = serde_json::from_str("\"2026-03-01T01:00:00.5+01:00\"").unwrap();
            assert_eq!(plain.0.to_rfc3339(), "2026-03-01T00:00:00+00:00");
            assert_eq!(offset.0.timestamp_millis(), plain.0.timestamp_millis() + 500);
        }
    }
}
pub mod approx_instant {
    use std::time::{Instant, SystemTime};

    use serde::{de::Error, Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S>(instant: &Instant, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let system_now = SystemTime::now();
        let instant_now = Instant::now();
        let approx = system_now - (instant_now - *instant);
        approx.serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Instant, D::Error>
    where
        D: Deserializer<'de>,
    {
        let de = SystemTime::deserialize(deserializer)?;
        let system_now = SystemTime::now();
        let instant_now = Instant::now();
        let duration = system_now.duration_since(de).map_err(Error::custom)?;
        let approx = instant_now - duration;
        Ok(approx)
    }
}

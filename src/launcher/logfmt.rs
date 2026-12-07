//! Turns the log4j XML events Mojang's logging config produces back into text.

#[derive(Default)]
pub struct LogFormatter {
    inside: bool,
    time: String,
    level: String,
    thread: String,
    logger: String,
    /// Multi-line CDATA being collected, and whether it is the stack trace.
    buf: Option<(bool, String)>,
    msg: String,
    thrown: String,
}

const CDATA_OPEN: &str = "<![CDATA[";
const CDATA_CLOSE: &str = "]]>";

fn attr<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let rest = &line[line.find(&format!(" {name}=\""))? + name.len() + 3..];
    rest.split('"').next()
}

impl LogFormatter {
    /// Consumes one output line and returns zero or more readable lines.
    pub fn feed(&mut self, line: &str) -> Vec<String> {
        let t = line.trim();
        if let Some((thrown, mut s)) = self.buf.take() {
            match line.find(CDATA_CLOSE) {
                Some(i) => {
                    s.push_str(&line[..i]);
                    self.finish(thrown, s);
                }
                None => {
                    s.push_str(line);
                    s.push('\n');
                    self.buf = Some((thrown, s));
                }
            }
            return Vec::new();
        }
        if t.starts_with("<log4j:Event ") {
            self.inside = true;
            self.msg.clear();
            self.thrown.clear();
            self.time.clear();
            if let Some(v) = attr(t, "logger") {
                self.logger = v.into();
            }
            if let Some(v) = attr(t, "level") {
                self.level = v.into();
            }
            if let Some(v) = attr(t, "thread") {
                self.thread = v.into();
            }
            if let Some(ms) = attr(t, "timestamp").and_then(|v| v.parse::<i64>().ok()) {
                if let Some(at) = chrono::DateTime::from_timestamp_millis(ms) {
                    self.time = at.with_timezone(&chrono::Local).format("%H:%M:%S").to_string();
                }
            }
            return Vec::new();
        }
        if !self.inside {
            return vec![line.to_string()];
        }
        if t.starts_with("<log4j:Message>") {
            self.section(line, "<log4j:Message>", false);
        } else if t.starts_with("<log4j:Throwable>") {
            self.section(line, "<log4j:Throwable>", true);
        } else if t.starts_with("</log4j:Event>") {
            self.inside = false;
            let short = self.logger.rsplit('.').next().filter(|s| !s.is_empty()).unwrap_or(&self.logger);
            let head = format!("[{}] [{}/{}] ({short}) {}", self.time, self.thread, self.level, self.msg.trim_end_matches('\n'));
            let mut out: Vec<String> = head.split('\n').map(str::to_string).collect();
            if !self.thrown.is_empty() {
                out.extend(self.thrown.trim_end_matches('\n').split('\n').map(str::to_string));
            }
            return out;
        }
        Vec::new()
    }

    fn section(&mut self, line: &str, tag: &str, thrown: bool) {
        let mut rest = &line[line.find(tag).map_or(0, |i| i + tag.len())..];
        if let Some(i) = rest.find(CDATA_OPEN) {
            rest = &rest[i + CDATA_OPEN.len()..];
        }
        match rest.find(CDATA_CLOSE) {
            Some(i) => self.finish(thrown, rest[..i].to_string()),
            None => self.buf = Some((thrown, format!("{rest}\n"))),
        }
    }

    fn finish(&mut self, thrown: bool, s: String) {
        if thrown {
            self.thrown = s;
        } else {
            self.msg = s;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_events_and_passes_plain_lines() {
        let mut f = LogFormatter::default();
        assert_eq!(f.feed("plain"), ["plain"]);
        let lines = [
            r#"<log4j:Event logger="net.minecraft.Main" timestamp="1700000000000" level="INFO" thread="Render thread">"#,
            "  <log4j:Message><![CDATA[hello",
            "world]]></log4j:Message>",
            "  <log4j:Throwable><![CDATA[boom]]></log4j:Throwable>",
            "</log4j:Event>",
        ];
        let out: Vec<String> = lines.iter().flat_map(|l| f.feed(l)).collect();
        assert!(out[0].ends_with("[Render thread/INFO] (Main) hello"), "{out:?}");
        assert_eq!(out[1..], ["world", "boom"]);
    }
}

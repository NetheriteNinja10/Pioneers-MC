package launcher

import (
	"fmt"
	"regexp"
	"strconv"
	"strings"
	"time"
)

// Mojang's logging config makes the game write log4j XML events. LogFormatter
// turns them back into readable "[12:00:01] [Render thread/INFO] (logger): text"
// lines; anything that is not XML passes through unchanged.
type LogFormatter struct {
	in                    bool
	ts                    string
	level, thread, logger string
	buf                   *strings.Builder // multi-line CDATA being collected
	which                 string           // "msg" or "throw"
	msg, throw            string
}

var attrRE = regexp.MustCompile(`(\w+)="([^"]*)"`)

const (
	cdataOpen  = "<![CDATA["
	cdataClose = "]]>"
)

// Feed consumes one output line and returns zero or more formatted lines.
func (f *LogFormatter) Feed(line string) []string {
	t := strings.TrimSpace(line)

	// Inside a multi-line CDATA section.
	if f.buf != nil {
		if i := strings.Index(line, cdataClose); i >= 0 {
			f.buf.WriteString(line[:i])
			f.finishSection()
		} else {
			f.buf.WriteString(line + "\n")
		}
		return nil
	}

	switch {
	case strings.HasPrefix(t, "<log4j:Event "):
		f.in = true
		f.msg, f.throw, f.ts = "", "", ""
		for _, m := range attrRE.FindAllStringSubmatch(t, -1) {
			switch m[1] {
			case "logger":
				f.logger = m[2]
			case "level":
				f.level = m[2]
			case "thread":
				f.thread = m[2]
			case "timestamp":
				if ms, err := strconv.ParseInt(m[2], 10, 64); err == nil {
					f.ts = time.UnixMilli(ms).Format("15:04:05")
				}
			}
		}
		return nil
	case f.in && strings.HasPrefix(t, "<log4j:Message>"):
		return f.section(line, "<log4j:Message>", "msg")
	case f.in && strings.HasPrefix(t, "<log4j:Throwable>"):
		return f.section(line, "<log4j:Throwable>", "throw")
	case f.in && strings.HasPrefix(t, "</log4j:Event>"):
		f.in = false
		out := fmt.Sprintf("[%s] [%s/%s] (%s) %s", f.ts, f.thread, f.level, shortLogger(f.logger), strings.TrimRight(f.msg, "\n"))
		res := strings.Split(out, "\n")
		if f.throw != "" {
			res = append(res, strings.Split(strings.TrimRight(f.throw, "\n"), "\n")...)
		}
		return res
	case f.in:
		return nil // other XML furniture (<log4j:Event> children we don't use)
	}
	return []string{line}
}

func (f *LogFormatter) section(line, tag, which string) []string {
	rest := line[strings.Index(line, tag)+len(tag):]
	if i := strings.Index(rest, cdataOpen); i >= 0 {
		rest = rest[i+len(cdataOpen):]
	}
	f.which = which
	if i := strings.Index(rest, cdataClose); i >= 0 {
		f.buf = &strings.Builder{}
		f.buf.WriteString(rest[:i])
		f.finishSection()
		return nil
	}
	f.buf = &strings.Builder{}
	f.buf.WriteString(rest + "\n")
	return nil
}

func (f *LogFormatter) finishSection() {
	s := f.buf.String()
	f.buf = nil
	if f.which == "msg" {
		f.msg = s
	} else {
		f.throw = s
	}
}

func shortLogger(l string) string {
	if i := strings.LastIndex(l, "."); i >= 0 && i < len(l)-1 {
		return l[i+1:]
	}
	return l
}

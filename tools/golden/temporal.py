"""Builds the temporal corpus replayed by crates/numlex-core/tests/temporal_golden.rs.

Run from the repository root:
    python3 tools/golden/temporal.py > tools/golden/temporal_corpus.tsv
    <swift oracle>/TemporalGolden tools/golden/temporal_corpus.tsv > crates/numlex-core/tests/golden/temporal.tsv
"""
from datetime import datetime
from zoneinfo import ZoneInfo
import json

def epoch(y, m, d, h, mi=0, s=0, tz="UTC"):
    return datetime(y, m, d, h, mi, s, tzinfo=ZoneInfo(tz)).timestamp()

configs = {
    "clock_utc": {"format": "legacy", "now": 1700000000, "zone": "UTC"},
    "clock_dst": {"format": "legacy", "now": epoch(2024, 3, 10, 1, 30, tz="America/New_York"), "zone": "America/New_York"},
    "clock_paris": {"format": "legacy", "now": epoch(2024, 6, 1, 10, 20, tz="Europe/Paris"), "zone": "Europe/Paris"},
    "clock_west": {"format": "west", "now": 1700000000, "zone": "UTC"},
    "tz_paris": {"format": "legacy", "now": epoch(2024, 6, 15, 12, 0, tz="Europe/Paris"), "zone": "Europe/Paris"},
    "tz_spring": {"format": "legacy", "now": epoch(2026, 3, 29, 12, 0, tz="Europe/Paris"), "zone": "Europe/Paris"},
    "tz_autumn": {"format": "legacy", "now": epoch(2026, 10, 25, 12, 0, tz="Europe/Paris"), "zone": "Europe/Paris"},
    "tz_winter": {"format": "legacy", "now": epoch(2026, 1, 15, 12, 0, tz="Europe/Paris"), "zone": "Europe/Paris"},
    "tz_custom": {"format": "legacy", "now": epoch(2024, 6, 15, 12, 0, tz="Europe/Paris"), "zone": "Europe/Paris", "custom": [{"name": "HQ", "identifier": "Asia/Tokyo"}]},
    "tz_broken": {"format": "legacy", "now": epoch(2024, 6, 15, 12, 0, tz="Europe/Paris"), "zone": "Europe/Paris", "custom": [{"name": "HQ", "identifier": "Not/AZone"}]},
    "tz_thief": {"format": "legacy", "now": epoch(2024, 6, 15, 12, 0, tz="Europe/Paris"), "zone": "Europe/Paris", "custom": [{"name": "Paris", "identifier": "Asia/Tokyo"}]},
    "ts_paris": {"format": "legacy", "now": epoch(2019, 4, 1, 12, 0, tz="Europe/Paris"), "zone": "Europe/Paris"},
    "ts_utc": {"format": "legacy", "now": epoch(2019, 4, 1, 12, 0, tz="UTC"), "zone": "UTC"},
    "ts_fr": {"format": "custom", "locale": "fr_FR", "decimal": ",", "grouping": " ", "displayGrouping": True, "compact": False, "legacy": False, "now": epoch(2019, 4, 1, 12, 0, tz="Europe/Paris"), "zone": "Europe/Paris"},
    "tc_utc": {"format": "legacy", "now": 1554112800, "zone": "UTC"},
    "span_utc": {"format": "legacy", "now": 1554112800, "zone": "UTC"},
    "span_notation": {"format": "legacy", "now": 1554112800, "zone": "UTC", "notation": "timespan"},
    "special_utc": {"format": "legacy", "now": epoch(2025, 1, 15, 12, 0), "zone": "UTC"},
    "work_us": {"format": "legacy", "now": epoch(2025, 1, 15, 12, 0), "zone": "UTC", "holidayRegion": "US"},
    "work_us_notation": {"format": "legacy", "now": epoch(2025, 1, 15, 12, 0), "zone": "UTC", "holidayRegion": "US", "notation": "timespan"},
    "work_de": {"format": "legacy", "now": epoch(2025, 1, 15, 12, 0), "zone": "UTC", "holidayRegion": "DE"},
    "work_zz": {"format": "legacy", "now": epoch(2025, 1, 15, 12, 0), "zone": "UTC", "holidayRegion": "ZZ"},
    "work_h9": {"format": "legacy", "now": epoch(2025, 1, 15, 12, 0), "zone": "UTC", "holidayRegion": "US", "hours": 9},
    "work_h11": {"format": "legacy", "now": epoch(2025, 1, 15, 12, 0), "zone": "UTC", "holidayRegion": "US", "hours": 11},
    "work_auto_us": {"format": "custom", "locale": "en_US", "decimal": ".", "grouping": ",", "displayGrouping": True, "compact": False, "legacy": False, "now": epoch(2025, 1, 15, 12, 0), "zone": "UTC", "holidayRegion": "automatic"},
    "work_auto_de": {"format": "west", "now": epoch(2025, 1, 15, 12, 0), "zone": "UTC", "holidayRegion": "automatic"},
    "work_2099": {"format": "legacy", "now": epoch(2099, 1, 15, 12, 0), "zone": "UTC", "holidayRegion": "US"},
}

cases = []

def add(cfg, lines):
    for line in lines:
        if line:
            cases.append((cfg, line))

add("clock_utc", [
    "3:30pm + 2 hours 15 minutes", "3:30pm - 2 hours 15 minutes", "3:30pm + 45 min",
    "3:30pm + 3h 25min", "11:30pm + 45 min", "12:30am - 45 min", "9:05am + 0 min",
    "3:30:15pm + 2 hours", "3:30pm + 3:30pm", "3:30pm - 3:30pm",
    "01:02:03 + 01:09:54", "01:02:03 - 00:00:03", "00:00:01.5 + 00:00:01",
    "00:00:01.5 + 00:00:01.5", "10:00:00 - 12:30:00", "01:02:03 as laptime",
    "2 hours as laptime", "3:30pm as laptime", "7:30am to 8:45pm", "4pm to 3am",
    "9am to 5pm", "10:00am to 10:30am", "10:00:30am to 10:01:00am",
    "25:00", "25:00 + 1 hour", "13:00pm", "10:75", "10:10:75", "3:30pm",
    "12:00am", "12:00pm", "3:30PM", "3:30 pm", "May 5 + 43 days",
    "1 h 45 min + 30 min", "5m", "5 m", "$24 per day × 12 hrs", "90 km / 3 h",
    "500 ms to s", "2 h 30 min / 5", "17:45 + 2 hours", "now + 3 hours", "6pm",
    "2am PST to GMT", "now+30 minutes",
])
add("clock_west", ["17:45 + 2 hours", "3:30pm + 2 hours 15 minutes", "7:30am to 8:45pm", "3:30pm"])
add("clock_dst", ["1:30am + 2 hours"])
add("clock_paris", ["now + 3 hours 25 minutes", "now + 20 hours", "now - 30 minutes", "now + 20 hours + 2 hours"])
add("tz_paris", [
    "time in Paris", "Tokyo time", "date in Vancouver", "6pm Sydney in Chicago",
    "2am PST to GMT", "3pm GMT+8 to Paris", "7:30am LAX to Japan",
    "time difference between Chicago and Paris", "difference between PDT & AEST",
    "difference between Chicago and Paris", "6pm Sydney in Paris", "10am Paris in Sydney",
    "time in Europe/Paris", "time in Paris, FR", "time in Tokyo", "time in Japan",
    "time in JP", "time in LAX", "time in KLAX", "time in Nowhereville",
    "date in Not/AZone", "time in Atlantis", "date in Tokyo", "today", "time", "now",
    "date", "6pm", "3pm", "May 5 + 2 days", "5 parsecs to m", "5 km to m",
    "3:30pm + 2 hours", "1 h 45 min + 30 min", "time in HQ", "time in   hq ",
    "time in GMT+5", "time in UTC+9:30", "time in Z", "time difference from London to Tokyo",
    "difference between London and Tokyo", "difference between London vs Tokyo",
    "difference between London & Tokyo", "time difference between London and Tokyo",
    "time in New York", "time in New York City", "time in Zürich", "time in Zuerich",
    "time in Portland, US", "time in Portland, ZZ", "time in Germany", "time in DE",
    "time in SFO", "time in KSFO", "time in GMT", "time in GMT+05:30", "time in GMT-3",
    "3pm London in Tokyo", "Moscow time", "Moscow time in Tokyo", "3pm PST to GMT+8",
    "time in Etc/GMT+5", "time in America/New_York", "difference between London and Tokyo",
    "time in Los Angeles", "time in LA", "time in Seoul", "time in Singapore",
])
add("tz_spring", [
    "time in Paris", "time in New York", "time difference between New York and Paris",
    "3pm New York in Paris", "3pm Paris in New York", "date in Paris", "date in New York",
    "2:30am Paris in UTC", "1:30am Paris in UTC", "3:30am Paris in UTC",
    "time in Paris", "time in Tokyo",
])
add("tz_autumn", [
    "time in Paris", "time in New York", "time difference between New York and Paris",
    "3pm New York in Paris", "3pm Paris in New York", "2:30am Paris in UTC",
    "2:30am New York in UTC", "3:30am Paris in UTC",
])
add("tz_winter", [
    "time in Paris", "time in New York", "time difference between New York and Paris",
    "3pm New York in Paris", "date in Paris", "date in Tokyo", "time in Tokyo",
])
add("tz_custom", ["time in HQ", "time in   hq ", "Tokyo time"])
add("tz_broken", ["time in HQ"])
add("tz_thief", ["time in Paris"])
add("ts_paris", [
    "April 1, 2019 3:30pm as iso8601", "2019-04-01T15:30:00 to date",
    "April 1, 2019 to timestamp", "current timestamp", "current unix timestamp",
    "1559740303.48 to date", "1733823083000 to date", "2019-04-01T15:30:00Z to date",
    "2019-04-01T15:30:00+05:30 to date", "2019-04-01T15:30 to date",
    "2019-04-01T15:30:00.500Z to date", "2019-04-01t15:30:00Z to date",
    "2019-04-01T15:30:00+0530 to date", "2019-04-01T15:30:00+05:30 as iso8601",
    "2019-04-01T15:30:00Z as iso8601", "2019-04-01T12:00:00+02:00 to timestamp",
    "1000000000000 to date", "1733823083000.5 to date",
    "1900-01-01T00:00:00Z to date", "1554112800 to date",
    "April 1, 2019 12:00pm as timestamp", "2020-02-29T12:00:00Z to date",
    "2019-03-31T01:30:00+01:00 as iso8601", "2019-01-15T12:00:00 as iso8601",
    "2019-03-31T02:30:00 to date", "2019-04-01T15:30:00 to date",
    "2019-13-01T15:30:00 to date", "2019-04-32T15:30:00 to date",
    "2019-04-01T25:30:00 to date", "2019-04-01T15:30:00+25:00 to date",
    "2019-04-01T15:30:00 extra to date", "not-a-date to date",
    "9999999999999999999 to date", "1e20 to date", "nan to date",
    "hello world as iso8601", "April 1, 2019 3:30pm as timestamp",
    "2019-04-01T15:30:00Z as timestamp", "April 1, 2019 as iso8601",
    "April 1, 2019 as timestamp", "April 1, 2019 as iso", "1,700,000,000 to date",
    "1700000000 to date", "1700000000 in date", "April 1, 2019 to date",
    "1 April 2019 15:30 to date", "2019-04-01 15:30 to date",
    "2019-04-01T15:30:00 to timestamp", "May 5 to timestamp", "May 5, 2026 to timestamp",
    "2026-03-29T02:30:00 to date", "2026-03-29T02:30:00 as iso8601",
    "2026-10-25T02:30:00 to date", "2026-10-25T02:30:00 as iso8601",
    "2026-03-29T01:30:00 to date", "2026-03-29T03:30:00 to date",
    "2026-10-25T01:30:00 to date", "2026-10-25T03:30:00 to date",
])
add("ts_utc", ["-86400 to date", "999999999999 to date", "current timestamp", "1559740303.48 to date"])
add("ts_fr", [
    "2019-04-01T15:30:00 to date", "2019-04-01T15:30:00Z to date",
    "current timestamp", "2019-04-01T15:30:00 as iso8601", "1559740303.48 to date",
])
add("tc_utc", [
    "03:10:20:05 at 30 fps + 50 frames", "00:10:20:50 @ 60 fps + 10 minutes",
    "00:30:10:00 @ 24 fps in frames", "43,440 frames @ 24 fps",
    "03:10:20:05 at 30 fps + 03:10:20:010", "03:10:20:05 at 12 fps - 00:20:35:00",
    "30 fps × 3 minutes", "15.6k frames / 24 fps", "00:00:00:35 at 30 fps",
    "00:00:00:010 at 24 fps", "00:00:59:59 at 60 fps + 2 frames",
    "00:00:00:5 at 1000 fps", "99:59:59:29 at 30 fps in frames",
    "03:10:20:05 + 50 frames", "50 frames + 03:10:20:05", "03:10:20:05 in frames",
    "03:10:20:05 at 0 fps", "03:10:20:05 at 1001 fps", "03:10:20:05 at 24.5 fps",
    "03:10:20:05 at 30 fps + 00:00:10:00 at 24 fps", "03:70:20:05 at 30 fps",
    "03:10:20 at 30 fps", "03:10:20:05:06 at 30 fps",
    "00:00:00:10 at 30 fps - 00:00:01:00", "0 frames at 24 fps - 1 frames",
    "9223372036854775807:00:00:00 at 30 fps",
    "999999999999999 frames × 9223372036854775807",
    "10 frames - 00:00:01:00 at 30 fps", "5 m/s to fps", "5 fps", "3:30pm",
    "2 hours 15 minutes", "the frame is ready", "03:10:20:05 at 30 fps",
    "15.6k frames / 24 fps in minutes", "30 fps * 2 minutes", "50 frames at 24 fps",
    "00:00:01:00 at 30 fps in seconds", "00:00:01:00 at 30 fps in minutes",
    "00:00:01:00 at 30 fps in hours", "00:00:01:00 at 30 fps in timecode",
    "1,000 frames at 30 fps", "100 frames at 24 fps", "24 fps", "03:10:20:05 @ 30fps",
    "03:10:20:05 at 30 fps in frames", "00:00:00:00 at 24 fps",
])
add("span_utc", [
    "5.5 minutes as timespan", "4.54 hours as timespan", "72 days as timespan",
    "3 hours 5 minutes 10 seconds", "3 hours 5 minutes 10 seconds in seconds",
    "3h 5m 10s in seconds", "3h 5m 10s", "1h45min", "2h 30m", "5m", "5 m", "10s",
    "3h 5m 10s as timespan", "120 minutes as timespan", "01:02:03 as timespan",
    "5 kg as timespan", "-5.5 minutes as timespan", "0 s as timespan",
    "1.5 yr as timespan", "3 hours 5 minutes 10 seconds as timespan",
    "30 minutes as timespan", "0.5 s as timespan", "59.9999 s as timespan",
    "3600 s as timespan", "1 ms as timespan", "-01:02:03 as timespan",
    "2 days 3 hours as timespan", "1 year as timespan", "14 months as timespan",
])
add("span_notation", [
    "5.5 minutes as timespan", "4.54 hours", "3 hours 5 minutes", "72 days",
    "3h 5m 10s", "120 minutes", "5", "3:30pm", "3:30pm + 2 hours",
    "01:02:03 + 01:09:54", "time difference between London and Tokyo",
    "150 minutes", "-90 minutes", "0.25 minutes",
])
add("special_utc", [
    "days until Christmas", "Easter 2027", "Easter", "Christmas", "christmas day",
    "Easter 2027 + 2 days", "Christmas + 5 days", "days until Easter",
    "DAYS UNTIL   christmas  day", "days until Festivus", "christmas plans",
    "easter eggs are tasty", "christmas in Paris", "Easter = 5", "days to Christmas",
    "days till Christmas", "days before Christmas", "days until xmas",
    "days until Easter Sunday", "days until easter day", "March 12 + 3 weeks 2 days",
    "May 5 + 43 days", "March 12 + 1 month 2 days", "March 12 - 3 weeks 2 days",
    "February 28 2024 + 1 day", "February 29 2024 + 1 year", "January 31 + 1 month",
    "March 12 + 99999999 days", "days until   ", "Easter 1500", "Easter 5000",
    "Easter 2025", "Easter 2026",
])
add("work_us", [
    "workdays in 3 weeks", "10 March to 17 March in workdays",
    "workdays from April 12 to June 15", "$500/workday × 4 weeks",
    "work hours in June", "work hours between March 12 and March 25",
    "55h in work days", "December 24 + 2 workdays", "weekdays in 3 weeks",
    "business days from April 12 to June 15", "3 July to 7 July in workdays",
    "$500/workday * 4 weeks", "$500 / workday * 4 weeks",
    "$500 per workday × 4 weeks", "work hours from March 12 to March 25",
    "workdays between May 1 and June 3", "today + 10 workdays",
    "December 24 + 1 workdays", "December 24 + 5 workdays", "workdays in 2 days",
    "workdays in -1 weeks", "weekday on December 24", "2 workdays",
    "May 5 + 2 weeks", "workdays in 3 weeks extra", "work hours in June 2025",
    "work hours in June 2026", "work hours in Zzz",
    "work hours between March 25 and March 12", "55h in workdays",
    "55h in weekdays", "3h 5m 10s in work days", "1 day in work days",
    "120 min in workdays", "December 24 + 2.5 workdays", "December 24 + 0 workdays",
    "December 24 + 200000 workdays", "May 5 + 1 workday", "May 5 + 1 workdays",
    "2 workdays after May 5", "workdays from April 12 to June 15 extra",
    "workdays between April 12 and June 15", "$500/workday × 4",
    "$500/workday × 2 weeks", "$abc/workday × 4 weeks", "$500/workday",
    "work hours in June 2025 extra", "work hours in", "work hours between May 1 and May 3",
    "$500 per workdays × 2 weeks", "$500/workday × 2 wks", "$500/workday × 2 wk",
    "€100/workday × 2 weeks", "100 USD/workday × 2 weeks",
])
add("work_us_notation", ["work hours in June", "workdays from April 12 to June 15", "$500/workday × 4 weeks"])
add("work_de", ["3 July to 7 July in workdays", "work hours in June"])
add("work_zz", ["workdays from April 12 to June 15", "work hours in June", "December 24 + 2 workdays", "workdays in 3 weeks"])
add("work_h9", ["work hours in June"])
add("work_h11", ["55h in work days"])
add("work_auto_us", ["3 July to 7 July in workdays"])
add("work_auto_de", ["3 July to 7 July in workdays"])
add("work_2099", ["workdays from April 12 to June 15"])


add("clock_utc", [
    "01:02:03 + 00:10:00", "01:02:03 as elapsed", "2 hours as elapsed",
    "9:00 to 17:30", "14:30 - 9:15", "24:00", "00:00", "23:59 to 00:01",
    "0:00 to 1:00", "12am to 12pm", "12pm to 12am", "5pm to 4pm",
    "6:00 + 2 hours", "3:30 pm + 2 hours", "3:30 p.m. + 1 hour",
])
add("tz_paris", [
    "time in Tokyo", "3pm London in Tokyo", "difference between London and Tokyo",
    "3pm London in Tokyo + 1 hour", "time in London", "time in Moscow",
    "Tokyo time", "London time", "Moscow time", "3pm London in Tokyo",
])
add("ts_paris", [
    "2024-05-01T10:30:00Z", "2024-05-01T10:30:00Z to date", "2024-05-01 to date",
    "2024-05-01", "1700000000 to date", "2024-05-01T10:30:00Z as iso8601",
    "2024-05-01T10:30:00+03:00 to timestamp", "2024-05-01T10:30:00Z to timestamp",
    "current timestamp", "1700000000 to timestamp", "1700000000 to date",
])
add("tc_utc", [
    "01:00:00:00 at 24 fps", "100 frames at 24 fps", "01:00:00:00 at 24 fps + 1 frames",
    "01:00:00:00 at 24 fps in frames", "100 frames at 24 fps in frames",
])
add("span_utc", [
    "3h 5m 10s as timespan", "120 minutes as timespan", "01:02:03 as timespan",
    "3h 5m 10s", "120 minutes", "01:02:03",
])
add("work_us", [
    "today + 10 workdays", "55h in work days", "55h in workdays",
    "workdays between May 1 and June 3", "$500/workday * 4 weeks",
    "workdays in 3 weeks", "today + 1 workday", "today - 1 workday",
    "today + 10 workdays", "May 1 + 10 workdays", "May 1 - 10 workdays",
])

print("\n".join(json.dumps(configs[cfg], separators=(",", ":")) + "\t" + line for cfg, line in cases))

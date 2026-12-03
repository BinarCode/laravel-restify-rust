"""Summarizes one `bench/run.sh` folder of oha results as Markdown tables.

For each scenario and concurrency it prints the median of the runs and, in brackets, the lowest and
highest run. Then it compares Restify (B) with the handlers written by hand (A). A difference is
only called measurable when the medians differ by more than the larger spread (highest minus
lowest run) of the two sides; otherwise the table says "within noise".
"""

import json
import pathlib
import re
import statistics
import sys

folder = pathlib.Path(sys.argv[1])
results = {}

for file in sorted(folder.glob("*.json")):
    match = re.fullmatch(r"(.+)-c(\d+)-run(\d+)", file.stem)
    if not match:
        continue
    name, concurrency, _ = match.groups()
    data = json.loads(file.read_text())
    codes = data.get("statusCodeDistribution", {})
    bad = {code: count for code, count in codes.items() if not code.startswith("2")}
    # oha cuts the requests still in flight when the time is up; those aren't failures.
    errors = {error: count for error, count in data.get("errorDistribution", {}).items()
              if error != "aborted due to deadline"}
    rss = int(file.with_suffix(".rss").read_text().strip() or 0)
    results.setdefault((name, int(concurrency)), []).append(
        {
            "rps": data["summary"]["requestsPerSec"],
            "p50": data["latencyPercentiles"]["p50"] * 1000,
            "p95": data["latencyPercentiles"]["p95"] * 1000,
            "p99": data["latencyPercentiles"]["p99"] * 1000,
            "rss": rss / 1024,
            "failed": sum(bad.values()) + sum(errors.values()),
        }
    )


def spread(runs, key, digits):
    values = [run[key] for run in runs]
    return f"{statistics.median(values):.{digits}f} [{min(values):.{digits}f}-{max(values):.{digits}f}]"


print(f"Median of {max(len(runs) for runs in results.values())} runs, [lowest-highest].\n")
print("| Scenario | Connections | Requests/s | p50 ms | p95 ms | p99 ms | Peak RSS MiB | Failed |")
print("| --- | --- | --- | --- | --- | --- | --- | --- |")
for (name, concurrency), runs in sorted(results.items(), key=lambda item: (item[0][1], item[0][0])):
    print(
        f"| {name} | {concurrency} | {spread(runs, 'rps', 0)} | {spread(runs, 'p50', 2)} | "
        f"{spread(runs, 'p95', 2)} | {spread(runs, 'p99', 2)} | {spread(runs, 'rss', 1)} | "
        f"{sum(run['failed'] for run in runs)} |"
    )


def compare(a_runs, b_runs, key):
    a = [run[key] for run in a_runs]
    b = [run[key] for run in b_runs]
    difference = statistics.median(b) - statistics.median(a)
    noise = max(max(a) - min(a), max(b) - min(b))
    percent = difference / statistics.median(a) * 100
    verdict = "measurable" if abs(difference) > noise else "within noise"
    return f"{percent:+.1f}% ({verdict})"


print("\nB compared with A (positive requests/s is faster; positive latency or memory is slower or bigger).\n")
print("| Compared | Connections | Requests/s | p50 | p99 | Peak RSS |")
print("| --- | --- | --- | --- | --- | --- |")
pairs = [("index15-B", "index15-A"), ("index100-B", "index100-A"), ("show-B", "show-A"), ("store-B", "store-A"),
         ("mcp-index15", "index15-B"), ("index15-token", "index15-B"), ("show-token-A", "show-A"),
         ("show-token", "show-B"), ("show-token", "show-token-A"), ("show-token-cached", "show-B"),
         ("store-token", "store-B"), ("store-token-wal", "store-token")]
for b, a in pairs:
    for concurrency in sorted({key[1] for key in results}):
        if (a, concurrency) in results and (b, concurrency) in results:
            a_runs, b_runs = results[(a, concurrency)], results[(b, concurrency)]
            print(
                f"| {b} vs {a} | {concurrency} | {compare(a_runs, b_runs, 'rps')} | {compare(a_runs, b_runs, 'p50')} | "
                f"{compare(a_runs, b_runs, 'p99')} | {compare(a_runs, b_runs, 'rss')} |"
            )

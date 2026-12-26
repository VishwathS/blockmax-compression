# Morning report (FALLBACK written by run_night.sh: the planner run failed)

Stop reason: usage limit lasted until the end of the budget (coder impl 20261226-14). Night 20261225-2319 (REAL NIGHT), 2026-12-25 23:19:10 to 2026-12-26 09:08:51. Tasks: 20261225-09 20261225-10 20261225-11 20261225-12 20261225-13 20261225-14 20261226-01 20261226-02 20261226-03 20261226-04 20261226-05 20261226-06 20261226-07 20261226-08 20261226-09 20261226-10 20261226-11 20261226-12 20261226-13 20261226-14 20261226-15.

Queue: 20261225-09 reviewed; 20261225-10 reviewed; 20261225-11 reviewed; 20261225-12 reviewed; 20261225-13 reviewed; 20261225-14 reviewed; 20261226-01 reviewed; 20261226-02 reviewed; 20261226-03 reviewed; 20261226-04 reviewed; 20261226-05 reviewed; 20261226-06 reviewed; 20261226-07 reviewed; 20261226-08 reviewed; 20261226-09 reviewed; 20261226-10 reviewed; 20261226-11 reviewed; 20261226-12 reviewed; 20261226-13 reviewed; 20261226-14 dropped from the queue; 20261226-15 NOT RUN (still queued in HANDOFF.md); 

Planner runs: 28/60. Coder runs: claude (model CLI default) | runs 39/60 (implement 20, report 19). program.md guard events: none.

## Night log (tail)
```
2026-12-26 05:35:51 committed research on explore/bs1: orch: review 20261226-12 20261226-13 (KEEP: 20261226-12 20261226-13)
2026-12-26 05:35:51 merged exp/20261226-12 into explore/bs1
Auto-merging src/access/readers/mod.rs
Auto-merging src/bs1/formats/mod.rs
2026-12-26 05:35:51 merged exp/20261226-13 into explore/bs1
2026-12-26 05:35:53 pushed: exp/20261226-12 exp/20261226-13 explore/bs1
2026-12-26 05:35:53 batch reviewed: 20261226-12 20261226-13 (kept: 20261226-12 20261226-13)
2026-12-26 05:35:53 planner-stepback: attempt 1
2026-12-26 05:36:34 planner-stepback: ok
2026-12-26 05:36:34 planner runs: 27/60 (planner-stepback rc 0)
2026-12-26 05:36:34 step back 6 (after 19 completed tasks) written for tasks: 20261226-10 20261226-11 20261226-12 20261226-13
2026-12-26 05:36:34 committed research on explore/bs1: orch: step back 6 (after 19 completed tasks)
2026-12-26 05:36:35 pushed: explore/bs1
2026-12-26 05:36:36 planner-task: attempt 1
2026-12-26 05:38:31 planner-task: ok
2026-12-26 05:38:31 planner runs: 28/60 (planner-task rc 0)
2026-12-26 05:38:31 queue 8: 20261226-14 20261226-15
2026-12-26 05:38:31 committed research on explore/bs1: orch: queue 20261226-14 20261226-15
2026-12-26 05:38:31 coder runs: 39/60 (coder-impl, claude default)
2026-12-26 05:38:31 coder-impl: attempt 1
2026-12-26 05:38:45 coder-impl: usage/rate limit (rc 1): sleeping 1800s, then retrying
2026-12-26 06:08:45 coder-impl: attempt 2
2026-12-26 06:08:46 coder-impl: usage/rate limit (rc 1): sleeping 1800s, then retrying
2026-12-26 06:38:46 coder-impl: attempt 3
2026-12-26 06:38:47 coder-impl: usage/rate limit (rc 1): sleeping 1800s, then retrying
2026-12-26 07:08:47 coder-impl: attempt 4
2026-12-26 07:08:48 coder-impl: usage/rate limit (rc 1): sleeping 1800s, then retrying
2026-12-26 07:38:48 coder-impl: attempt 5
2026-12-26 07:38:49 coder-impl: usage/rate limit (rc 1): sleeping 1800s, then retrying
2026-12-26 08:08:49 coder-impl: attempt 6
2026-12-26 08:08:49 coder-impl: usage/rate limit, and the budget ends before a retry; giving up
2026-12-26 08:08:49 STOP: usage limit lasted until the end of the budget (coder impl 20261226-14)
2026-12-26 08:08:49 stopping: usage limit lasted until the end of the budget (coder impl 20261226-14)
2026-12-26 08:08:49 planner runs tonight: 28/60 (task 8, devil's advocate 7, review 7, step back 6); queue: 20261225-09 reviewed; 20261225-10 reviewed; 20261225-11 reviewed; 20261225-12 reviewed; 20261225-13 reviewed; 20261225-14 reviewed; 20261226-01 reviewed; 20261226-02 reviewed; 20261226-03 reviewed; 20261226-04 reviewed; 20261226-05 reviewed; 20261226-06 reviewed; 20261226-07 reviewed; 20261226-08 reviewed; 20261226-09 reviewed; 20261226-10 reviewed; 20261226-11 reviewed; 20261226-12 reviewed; 20261226-13 reviewed; 20261226-14 dropped from the queue; 20261226-15 NOT RUN (still queued in HANDOFF.md); 
2026-12-26 08:08:49 coder runs tonight: claude (model CLI default) | runs 39/60 (implement 20, report 19)
2026-12-26 08:08:49 planner-morning: attempt 1
2026-12-26 08:08:50 planner-morning: usage/rate limit (rc 1): sleeping 1800s, then retrying
2026-12-26 08:38:50 planner-morning: attempt 2
2026-12-26 08:38:51 planner-morning: usage/rate limit (rc 1): sleeping 1800s, then retrying
2026-12-26 09:08:51 planner did not write MORNING_REPORT.md: writing a fallback from the logs
```

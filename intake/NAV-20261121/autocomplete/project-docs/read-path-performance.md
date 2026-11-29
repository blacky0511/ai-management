# Management/read-path performance changes

This change reduces local reporting and management-view work. It does not change search behavior, typing/scroll/dwell timings, worker concurrency, account recovery, rate limits, ownership/receipt validation, journal durability or execution admission. It does not raise keyword/import limits or start work.

## Confirmed bottleneck and implementation

`execution_statistics.read_execution_statistics` previously scanned every `(day, keyword)` count for every output cell. Each validated source is now indexed once into overall, per-day and per-keyword totals. Specific day/keyword cells use the existing counter directly. Evidence parsing, ownership binding, KST dates, cross-ledger receipt deduplication and unknown-source handling are unchanged. There is no stale-result or authorization cache.

A deterministic test instruments the aggregation counters: 1, 100 and 1,000-keyword views each traverse source counters exactly twice in total, instead of once per output cell. Sparse mixed-source, linked-receipt and unavailable-source projections match the direct-reference calculation.

### Synthetic benchmark, not a live search run

Python 3.12 on this machine, three calls per variant, seven days and one synthetic receipt per keyword/day. The baseline is commit `30ba0465`; both implementations return exactly the same result. Fixture construction and profiling are not part of these wall-time medians.

| Keywords | Receipt rows | Baseline median | Updated median |
| ---: | ---: | ---: | ---: |
| 1 | 7 | 1.486 ms | 1.433 ms |
| 100 | 700 | 56.704 ms | 21.326 ms |
| 1,000 | 7,000 | 3,772.256 ms | 209.618 ms |

This is about a 94% reduction in the measured statistics-read function, not a claim about end-to-end search throughput. All fixtures are temporary and independent of operating ledgers.

## Desktop history

The desktop performs one background read at a time. The worker calls only the read function and places its result in a mailbox; the Tk thread alone updates widgets. Concurrent polls cannot queue another read. Closing prevents new reads/updates and discards late results.

History rows have stable IDs and are diffed by date/keyword. Unchanged 1,000-keyword results cause zero tree writes, while count changes update the affected rows. Open dates, selection, focus and scrolling are retained. A failed read is labeled stale or unavailable; unknown-source counts do not become zero. The first insertion of a large history still has a rendering cost.

## Web management views

- The keyword editor renders at most 50 rows per page, retaining the full unsaved draft and global row indices. Page changes never save or start work. The explicit Save/Start actions still validate and use the entire dataset, as before.
- Keyword history rows are not rendered while their details section is closed. When opened, at most 50 rows are rendered per page. Global totals, unknown values and source boundaries are unchanged.
- Existing 1,000-campaign import and 10,000-keyword validation limits remain unchanged. Pagination changes rendering, not execution capacity or authorization.

## Dashboard database reads

For mixed campaign kinds, grouping the exact count dataset by `campaignKind` returns the full count and the SLOT-only sum in one query. Exact duplicate aggregate calls within one request share the same promise. Canonical identity includes the method and complete arguments; there is no cross-request/user cache.

Synthetic database-client tests verify the existing query builder over 1,296 role/filter/status combinations. Campaign read counts are 21 to 13 for mixed/PLACE views, 13 to 12 for SLOT without explicit status, and unchanged 13 for SLOT with explicit ACTIVE. These are query-count measurements, not production latency measurements. Authentication, owner expansion, expiry reconciliation and their ordering are unchanged.

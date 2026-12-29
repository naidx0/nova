These are the places I would read, the best one first.

**On the web**

- [Use The Index, Luke](https://use-the-index-luke.com/sql/where-clause/functions/case-insensitive-search): why `lower()` hides an index, with a drawing. Ten minutes
- [PostgreSQL: Indexes on Expressions](https://www.postgresql.org/docs/current/indexes-expressional.html): the same in one page, from the makers
- [PostgreSQL: CREATE INDEX CONCURRENTLY](https://www.postgresql.org/docs/current/sql-createindex.html#SQL-CREATEINDEX-CONCURRENTLY): what it does while people buy
- https://github.com/drizzle-team/drizzle-orm/issues/4106 is open, and says that our tool cannot write such an index by itself

**In your project**

- `src/search/find.ts:42` asks with `lower()`
- `src/db/schema.ts:118` has the old index
- `migrations/0031_search_without_capitals.sql` is the change of 4 November
- `reports/slow-pages.csv` has all my times, 1,240 rows
- `docs/decisions/2024-search-in-the-database-and-not-in-a-service-of-its-own.md` says why there is no search service

Start with the first one and `src/search/find.ts:42` beside it.

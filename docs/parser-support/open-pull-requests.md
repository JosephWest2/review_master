# Open pull requests

These open pull requests would add or change entries. They are not on `main`. A pull request adds its rows to the language pages when it merges.

| Pull request | Non-test lines | Test lines |
| --- | ---: | ---: |
| [#142](https://github.com/JosephWest2/review_master/pull/142) Java methods from declared receiver types | 2,623 | 4,284 (127 tests) |
| [#145](https://github.com/JosephWest2/review_master/pull/145) JavaScript and TypeScript methods from declared receivers | 2,669 | 2,984 (85 tests) |
| [#148](https://github.com/JosephWest2/review_master/pull/148) Rust methods for explicitly typed receivers | 2,620 | 3,399 (91 tests) |
| [#263](https://github.com/JosephWest2/review_master/pull/263) attach prebuilt SCIP indexes | 1,702 | 1,009 (18 tests) |

## The question they raise

#142, #145 and #148
add method lookup from declared receivers, at about 2,600 non-test lines each. #263 preloads
ranked lists for every name. Their largest parts guard constructed cases: the 64-item field
ranking in #142, and the replacement guard in #145 (about 1,700 lines). With #263 showing
choices on hover, do the guards still pay?

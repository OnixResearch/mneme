# BEIR adapter

Read `corpus.jsonl` (`_id`, optional title, text), `queries.jsonl` (`_id`, text),
and `qrels/<split>.tsv` (query-id, corpus-id, score). Pin exact bytes in the
existing report. Use every corpus document for every judged query; qrels must
never narrow candidate generation. Combine title and text once and keep the
upstream identifier distinct from Mneme source identity.

Reject malformed inputs, duplicate identifiers, unknown qrel references and
inconsistent judgments. Preserve graded relevance. Empty rankings score zero;
failed and limited runs remain explicitly incomplete. A query limit does not
shrink the corpus or become a full benchmark claim.

SciFact test is the first new measurement: 300 queries over 5,183 abstracts.
It measures scientific claim-to-evidence ranking, not claim verification,
conversation memory, image understanding, or answer accuracy. Do not tune
parameters using the test judgments. Record the dataset release, hash,
licensing and upstream metric comparison in the benchmark documentation.

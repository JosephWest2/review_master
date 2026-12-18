# Spec: language navigation text → parser-support rows

**Purpose.** Each passage of the old documents (at `b7d8fa01`) that describes one language ends in
one of three ways. It becomes a row with a status on that language's #275 page
(`docs/parser-support/<lang>.md`, branch `pr275`, rows as of `e2decb95`), it amends an existing
row, or it is dropped with a reason. Nothing goes to a `notes/` page.

**Projected size.** Language pages are not counted against the cap. The change there is a
`Status` column on every row (368 entries), plus 6 new rows and 9 amended rows listed below.
The general statements for `using.md`, `requirements.md` and `parser-support.md` add about
14 lines, listed under Handoffs.

## How status is assigned

Every row on every language page gets one status. Use these rules on all pages:

- **works**: the row's answer is the intended one. This covers a jump, an outside answer, a card,
  a deliberate "nothing", and a list that follows D3 (rows marked Q5 included).
- **known failure**: the row is marked **Wrong.**, or a fixture marks the case `known failure`.
  A fixture result replaces the row text where they differ, because the fixtures landed after
  #275's snapshot.
- **not built**: the row says "No", is listed under "Not supported", or is planned.

After the status, give the basis. That is the fixture path under `crates/server/tests/navigation/`
when one exists, otherwise "unit test" or "code". A † row is "code" until a fixture confirms it.
The entry id stays on every row even after the notes pages are removed: the fixtures (`// entry:`)
and `crates/server/tests/navigation/README.md` cite ids, and the README says ids come from
`docs/parser-support.md`.

Item format: *row (case → what the reader gets)* · status · basis · source.

## Every language (`every-language.md`)

- Amend `all.def.goto-labels`: Go labels are plain text, not a link. C# and PHP labels get no
  answer (link, nothing). · works · fixtures `go/goto-labels.go`, `cs/goto-labels.cs`,
  `php/goto-labels.php` · fixture text; old docs silent.
- Amend `all.def.break-continue-labels` basis: · known failure · fixtures
  `js/break-continue-labels.js`, `java/break-continue-labels.java`; Go part · works · code.
- `all.doc.walk-limit-64`: a long comment shows its tail, not its head · known failure · code
  (`extract/documentation.rs`) · code-intelligence.md:409-415 (the old text says "at most 64
  siblings", which is wrong; drop the old sentence).
- `all.hl.no-grammar-languages` (Kotlin, Swift, Ruby, Zig, Lua, SQL are plain text) · not built ·
  code (`lib.rs` `Grammar::named`) · code-intelligence.md:1051-1056.
- `all.def.skipped-file-marks-side-incomplete`: add "a JavaScript call with more alternatives than
  the extraction limit" to the reasons a file is skipped · works · unit test
  `javascript_call_alternatives_never_publish_a_partial_index` · code-intelligence.md:855-859.

## C (`c.md`)

- Amend `c.def.callback-parameters-in-c`: there is also a second case. With
  `void each(void (*cb)(int count), int count) { cb(count); }`, `count` in the body is a list of
  both instead of a jump to the parameter · known failure · fixture `c/callback-parameters.c`
  (C++ control `cpp/callback-parameters.cpp` works) · code-intelligence.md:625-630.
- `c.doc.comments-inside-declaration`, `c.doc.first-line-declarators-share`,
  `c.doc.typedef-alias-list` · works · unit tests `documentation_on_each_c_and_cpp_declarator`,
  `documentation_stops_sharing_at_an_interrupted_middle_alias` · code-intelligence.md:420-431.
  Drop the clause about comments inside parameter lists and array sizes: it is a fine point of
  the same rule, and `documentation.rs` states it.
- `c.doc.doxygen-markers` · works · unit test · code-intelligence.md:437.
- `c.def.header-grammar-choice` · works · unit tests `header_grammar_is_independent_of_cached_source_suffixes`,
  `c_header_keywords_and_macros_keep_c_bindings` · code-intelligence.md:682-689. Drop the list
  of C++ constructs and the arithmetic check (mechanism, in `extract/conditions.rs`).
- `c.def.ifdef-branches-listed` · works · unit test `conditional_definitions_are_never_tiebroken_by_position` ·
  code-intelligence.md:573-577.
- `c.imp.quoted-include` · works; `c.imp.angle-include-and-system-names` (never an outside answer)
  · not built · code `resolve/modules.rs` · code-intelligence.md:551-556, 902.
- `c.def.designated-initializer-field` · works (list) · fixture `c/designated-initializer-field.c`.

## C++ (`cpp.md`)

- **New row**, Uses: "A call inside an out-of-line member body, as in
  `namespace detail { int helper(); } int helper(); int detail::Reader::run() { return helper(); }`
  → jumps to the global `helper`. C++ finds `detail::helper`." · known failure · code (read, not
  run): `extract.rs` `container` records no owner for an out-of-line body. `resolve.rs` `lexical`
  therefore skips `detail::helper`, because its owner differs, and keeps the global. Needs a
  fixture `cpp/out-of-line-body-lookup.cpp`. · contradicts code-intelligence.md:613-619.
- Amend `cpp.def.namespace-members`: inside `namespace n { … }`, a global of the same name is
  chosen over the namespace's own member (the same skip as above) · known failure · code · needs
  the same fixture. If the fixture shows otherwise, drop this item.
- `cpp.def.condition-declaration` · works · fixture `cpp/condition-declaration.cpp` ·
  code-intelligence.md:591-596.
- `cpp.def.for-condition-declaration` · works · unit tests `for_condition_shadows_after_initializer_through_update`,
  `for_condition_declarations_can_parse_cleanly_as_arithmetic` · code-intelligence.md:594-598,
  measurements.md:973-986.
- `cpp.def.grouped-condition-declarator` · works · unit tests `grouped_condition_declarators`,
  `qualified_condition_lookup_distinguishes_types_from_values`, `out_of_line_definitions_search_their_owner_before_outer_imports`
  · code-intelligence.md:598-624, 649-676, measurements.md:1003-1012. All owner, namespace,
  directive and macro rules are mechanism for this one row. Drop them.
- `cpp.def.comment-between-hash-and-directive` · works · code `extract/conditions.rs` `recover` ·
  code-intelligence.md:671-673.
- `cpp.def.prototype-parameter-scope` (including `requires(T v)`, defaulted parameters and packs) ·
  works · fixture `cpp/callback-parameters.cpp`; unit tests `requires_parameters_end_with_the_requirement_body`,
  `defaulted_and_pack_parameters_stay_with_their_prototype` · code-intelligence.md:620-630.
- Amend `cpp.def.callback-typedef-recovery`: in a member-pointer callback `(Reader::*F)(int)`,
  `Reader` may get no answer · not built · unit test `qualified_member_function_types_keep_their_local_parameters` ·
  code-intelligence.md:638-640, measurements.md:1101-1108.
- `cpp.doc.recovered-callback-typedef` · works · code-intelligence.md:644-646.
- `cpp.def.range-for-binding`, `cpp.def.lambda-init-capture` · works · unit tests `cpp_range_lifetimes`,
  `cpp_lambda_capture_scope` · code-intelligence.md:677-681.
- `cpp.def.lambda-direct-init-capture`, `cpp.def.damaged-capture-list` · works · unit tests
  `cpp_lambda_direct_initialization`, `cpp_damaged_capture_lists_possible_bindings` ·
  code-intelligence.md:690-697.
- `cpp.def.catch-parameter` · works · unit test `cpp_handler_lifetimes` · code-intelligence.md:579.
- `cpp.def.template-type-parameters` · known failure · fixture `cpp/template-type-parameters.cpp`.
- `cpp.imp.namespace-alias` · not built. This contradicts code-intelligence.md:609-610 ("follows
  namespace aliases"), which holds only inside the condition check.
- `cpp.hl.uppercase-c-and-h` · works · code-intelligence.md:298-300.

## C# (`csharp.md`)

- Amend `cs.mem.extension-methods-on-this`: `this.Render()` with a parameterless `Render()`
  ignores extension methods. With another direct overload such as `Render(int)`, it is a list of
  the direct overloads · works · unit test `a_parameterless_instance_method_wins_without_argument_or_type_inference`,
  code `resolve/cs.rs` `this_member` · corrects code-intelligence.md:754-755 ("takes
  precedence"). An extension that takes only the receiver cannot supply `this.Render(1)`: · works ·
  unit test `an_impossible_argument_count_cannot_jump_even_with_no_indexed_extension` ·
  code-intelligence.md:750-758.
- `cs.def.enclosing-type-and-namespace-lookup`, `cs.imp.directive-placement`, `cs.imp.qualified-names`
  · works · unit tests `enclosing_namespaces_precede_compilation_unit_imports`,
  `uncertain_qualifiers_do_not_fall_through_to_a_bare_type` · code-intelligence.md:699-704.
- `cs.def.pattern-and-out-variables`, `cs.def.condition-and-embedded-statement-scopes`,
  `cs.def.switch-sections`, `cs.def.catch-parameter-and-filter`, `cs.def.using-and-fixed-resources`
  · works · unit tests `switch_local_lifetimes`, `handler_parameters_and_filter_locals_end_with_the_catch_clause`,
  `resource_statements_and_declarations_have_different_endpoints` · code-intelligence.md:706-716.
- `cs.def.linq-range-variables` · works · unit test `query_locals_end_at_continuations_and_exclude_their_sources` ·
  code-intelligence.md:718-722.
- `cs.def.accessor-value-and-field`, `cs.def.lambda-and-anonymous-method-parameters` · works · unit
  tests `implicit_accessor_value_shadows_members_across_spellings`,
  `backing_field_keyword_depends_on_source_spelling_and_property_body` · code-intelligence.md:724-730.
- `cs.imp.using-static` · works · unit test `static_imports_need_evidence_of_accessible_static_members` ·
  code-intelligence.md:732-736.
- `cs.mem.inherited-members-base-list`, `cs.mem.overload-resolution`, `cs.mem.explicit-type-arguments`
  · works · unit tests `inherited_overloads_remain_candidates_for_bare_and_this_calls`,
  `explicit_method_arguments_cannot_bind_a_wrong_arity_in_an_inner_type` ·
  code-intelligence.md:738-748, 1065-1066, measurements.md:851-853.
- `cs.mem.extension-blocks`, `cs.def.escaped-identifiers` · works · unit tests
  `generic_extension_blocks_keep_their_methods_and_their_neighbours`, `escaped_identifiers_match_at_calls_and_declarations` ·
  code-intelligence.md:760-766.
- `cs.def.partial-types` · works · fixture `cs/partial-types/` · code-intelligence.md:576, 904.
- `cs.def.conditional-compilation` · works (both branches list; a declaration in an inactive branch
  still jumps) · code. This settles the old "`#ifdef`" wording at code-intelligence.md:576 for C#.
- `cs.imp.global-using`: implicit usings from `.csproj` are not read · not built · code
  `resolve/cs.rs` · code-intelligence.md:904.
- `cs.imp.external-namespaces` (`using System;` names get nothing, never an outside answer) · not
  built · code `resolve/cs.rs` `imported` · contradicts code-intelligence.md:554-556.
- `cs.def.named-arguments-and-initializer-members` · known failure · fixture
  `cs/named-arguments-and-initializer-members.cs`.
- `cs.doc.notice-auto-generated` · works · unit test `documentation_stops_at_csharp_generated_file_headers` ·
  code-intelligence.md:474-476.

## Go (`go.md`)

- `go.def.type-switch-and-select-bindings`: amend with the fixture's second case. Without an outer
  `v`, the case variable gets nothing · known failure · fixture `go/type-switch-binding.go`.
- `go.def.type-parameters` · known failure · fixture `go/type-parameters.go`.
- Amend the Uses row "A `break`, `continue` or `goto` label": `goto` is plain text · works ·
  fixture `go/goto-labels.go`.
- `go.doc.group-members`, `go.doc.directives` · works · unit tests `documentation_on_go_group_members`,
  `documentation_recognizes_directives_in_their_language` · code-intelligence.md:432-433, 478-479.
- `all.doc.trailing-same-line-comment` · works · fixture `go/trailing-same-line-comment.go`.
- `go.imp.same-package`, `go.imp.module-path-from-root-go-mod`, `go.imp.no-go-mod-directory-match`
  · works; `go.imp.outside-module` (in-repository modules outside the root module get an outside
  answer) · not built · code `resolve/modules.rs` · code-intelligence.md:901.

## Java (`java.md`)

- `java.imp.single-type-import-precedence`, `java.imp.same-package-and-wildcards` · works · unit
  test `java_single_type_import_precedes_siblings_and_wildcards` · code-intelligence.md:538-542, 903.
- `java.imp.static-import` · not built · code `resolve/modules.rs` · code-intelligence.md:903 (the
  old row omits it).
- `java.def.catch-parameter`, `java.def.try-resource`, `java.def.switch-block-locals`,
  `java.def.switch-case-patterns`, `java.def.lambda-parameters` · works · unit tests
  `java_handler_lifetimes`, `java_resource_lifetimes`, `java_switch_local_lifetimes`,
  `java_case_pattern_lifetimes`, `java_lambda_lifetimes` · code-intelligence.md:579-584.
- `java.def.instanceof-pattern-flow`, `java.def.instanceof-guard-exit` · works · unit tests
  `java_conditional_pattern_paths`, `java_uncertain_pattern_exit_lists_both_names` ·
  code-intelligence.md:586-589.
- `java.def.bare-call-jumps-to-local` · known failure · fixture `java/bare-call-jumps-to-local.java`.
- `java.def.generic-type-parameters` · known failure · fixture `java/generic-type-parameters/`.

## JavaScript and TypeScript (`javascript-typescript.md`)

- `js.hl.local-binding-masks-builtin`, `js.hl.reexport-clause-not-builtin`,
  `js.hl.uncertain-suppresses-builtin` · works · code `highlight/locals.rs` ·
  code-intelligence.md:255-266. Drop the finer scope rules: method parameters, computed names,
  `using`/`await using` and per-fence scope (`locals.rs` `has_using`).
- `js.def.block-scope-let-const`, `js.def.switch-case-scope`, `js.def.var-function-scope`,
  `js.def.named-expression-private`, `js.def.constructor-is-a-value` · works · unit tests
  `javascript_closures_see_later_lexical_bindings_in_their_block`,
  `javascript_switch_cases_share_a_scope_that_excludes_the_discriminant`,
  `javascript_var_belongs_to_the_function_body_across_blocks_and_loops`,
  `javascript_named_expressions_are_private_and_declarations_remain_visible`,
  `javascript_constructor_is_a_lexical_value` · code-intelligence.md:793-802.
- `js.def.members-do-not-bind-bare-names`, `js.mem.this-in-class-declaration`,
  `js.mem.this-outside-class-declaration` · works · unit tests
  `javascript_member_declarations_do_not_bind_bare_names`,
  `javascript_this_distinguishes_instance_and_static_members`,
  `javascript_nested_methods_have_their_own_this_but_arrows_inherit_it` · code-intelligence.md:804-812.
  TypeScript abstract classes have no class identity, so `this` in them gives a list: see
  `ts.def.abstract-class-not-a-definition` · not built · code.
- `js.mem.this-method-replacement`, `js.mem.computed-class-key`, `js.mem.inheritance-not-followed`
  · works · unit tests `javascript_class_and_prototype_writes_respect_the_receiver`,
  `javascript_computed_class_keys_can_replace_public_methods`,
  `javascript_inherited_instance_properties_compete_with_prototype_methods`,
  `javascript_computed_base_field_can_hide_a_derived_method` · code-intelligence.md:814-824.
- `js.mem.this-field-assignment-lists` (each `this.x = v` field also lists) · works (Q5 list) ·
  code `extract.rs` · corrects code-intelligence.md:814-816, which implies only methods list.
- `js.imp.commonjs-require-binding`, `js.imp.require-binding-validity`, `js.mem.require-member-writes`
  · works · unit tests `javascript_require_needs_an_initialized_and_unambiguous_receiver`,
  `javascript_member_writes_make_require_targets_uncertain` · code-intelligence.md:826-838.
- Amend `js.mem.computed-call-writes`: a call with more alternatives or nested wrappers than the
  limit leaves the file without navigation and marks the side incomplete · works · unit test
  `javascript_call_alternatives_never_publish_a_partial_index` · code-intelligence.md:855-859.
  The rest of 840-884 is mechanism: drop it. It is in `extract.rs` and the `lexical_bindings.rs`
  tests (`javascript_visible_call_alternatives_preserve_argument_positions`,
  `javascript_only_objects_returned_by_the_expression_compete`,
  `javascript_unknown_writes_leave_private_and_other_receivers_intact`).
- Amend `js.mem.untracked-writes` example: add a bound helper stored in a variable
  (`const a = Object.assign.bind(null, lib); a({run(){}})`) as the same failure · known failure ·
  fixture `js/untracked-writes/` (alias form only; the bound form is read from code) ·
  code-intelligence.md:861-866.
- `js.doc.each-variable-declarator`, `js.doc.lint-directives`, `js.doc.file-pragmas`,
  `ts.doc.triple-slash-directives`, `js.doc.notice-preserved-banner` · works · unit tests
  `documentation_on_each_javascript_variable`, `documentation_skips_javascript_file_pragmas`,
  `documentation_skips_typescript_triple_slash_directives`, `documentation_skips_preserved_banners` ·
  code-intelligence.md:417-419, 450-455, 484-491.
- `js.imp.relative-named-import`, `js.imp.namespace-import` · works;
  `js.imp.export-clause-not-exported`, `js.imp.default-import-relative`, `js.imp.reexport`,
  `js.imp.commonjs-export-shapes`, `ts.imp.paths-alias` · not built · code `bindings.rs`
  `exported`, `resolve/modules.rs` · code-intelligence.md:899, 907-909, and 552 (the old step 4
  claims path aliases; this is wrong).
- `js.imp.from-inside-module-path` · works (list) · fixture `js/from-inside-module-path/`.
- `js.def.jsx-attribute-name`, `js.def.destructuring-key` · known failure · fixtures
  `js/jsx-attribute-name.jsx`, `js/destructuring-key.js`.

## PHP (`php.md`)

- `php.imp.class-use-precedence` · works · unit test `php_class_use_and_alias_precede_namespace_siblings` ·
  code-intelligence.md:538-542.
- `php.imp.use-in-extends-implements-instanceof`, `php.imp.trait-use-in-class` · known failure ·
  fixtures `php/use-in-extends-implements-instanceof/`, `php/trait-use-in-class/` · contradicts
  code-intelligence.md:538-540 ("for a simple type name").
- **New row** (or amend `php.imp.composer-psr4`): "Classes found through `composer.json` PSR-4
  paths" · not built · code-intelligence.md:1067-1068. The old text says "planned". Add it to
  `planned.md` only if the owner confirms the plan.
- `php.imp.namespace-siblings`, `php.imp.literal-relative-include` · works ·
  code-intelligence.md:905, 1067-1070.
- `php.def.variable-and-function-share-a-name`, `php.def.named-argument-label` · known failure ·
  fixtures `php/variable-and-function-share-a-name.php`, `php/named-argument-label.php`.
- `php.doc.phpdoc-tags-literal` · works · ui.md:549.

## Python (`python.md`)

- `py.def.comprehension-scope` · works · unit tests `python_comprehension_bindings`,
  `python_comprehension_bindings_follow_evaluation_order` · code-intelligence.md:773-776.
- `py.def.parameter-defaults-outer-scope`, `py.def.class-scope-execution-order`,
  `py.def.class-bare-annotation`, `py.def.class-del`, `py.def.class-conditional-binding` · works ·
  unit tests `python_defaults_run_outside_the_function_body`,
  `python_class_lookup_follows_execution_order_and_skips_method_bodies`,
  `python_bare_annotations_do_not_replace_values`, `python_class_deletion_removes_values_and_imports_until_rebound`,
  `python_conditional_deletion_can_restore_a_global_import` · code-intelligence.md:778-785.
- `py.def.closures-see-later-bindings`, `py.imp.module-receiver`,
  `py.imp.local-class-and-conditional-imports`, `py.def.with-target`, `py.def.except-alias` · works
  · unit tests `python_closures_capture_later_imports_and_loop_targets`,
  `python_receiver_lookup_checks_shadowing_before_treating_an_alias_as_a_module`,
  `python_with_aliases_bind_in_the_surrounding_scope`, `python_exception_alias_only_binds_in_the_handler` ·
  code-intelligence.md:787-791.
- `py.doc.comment-alignment`, `py.doc.docstring`, `py.doc.tool-directives`,
  `py.doc.notice-encoding-declaration` · works · unit tests `documentation_on_first_python_definition`,
  `documentation_across_python_tool_directives` · code-intelligence.md:434-436, 447, 480-483.
- `py.imp.root-and-src-packages`, `py.imp.relative-imports` · works · code-intelligence.md:900.
- `py.imp.from-import-submodule` · known failure · fixture `python/from-import-submodule/` ·
  contradicts code-intelligence.md:900.
- `py.imp.stub-and-source-compete` · works (list) · fixture `python/stub-and-source-compete/`.
- `py.card.builtins` (`len` and `sum` open their source), `py.card.statistics` · works ·
  ui.md:584-587, code-intelligence.md:403-405.

## Rust (`rust.md`)

- `rust.def.if-let-while-let-scope`, `rust.def.match-arm-bindings-and-guards`,
  `rust.def.or-pattern-alternatives-listed` · works · unit tests `rust_conditional_bindings`,
  `rust_guard_bindings_shadow_the_arm_only_after_their_initializer`, `rust_alternative_bindings_are_listed` ·
  code-intelligence.md:768-771.
- `rust.def.cfg-alternatives-listed` · works · code-intelligence.md:577.
- `rust.doc.outer-docs-merge`, `rust.doc.doc-attribute-literal`, `rust.doc.ordinary-comment-fallback`,
  `rust.doc.inner-docs-excluded`, `rust.doc.notice-skips-to-explicit-docs` · works · unit tests
  `documentation_prefers_rust_outer_docs_over_ordinary_blocks_and_lines`,
  `documentation_prefers_rust_raw_doc_literals`, `documentation_prefers_explicit_rust_docs_across_header_notes` ·
  code-intelligence.md:437-444.
- `rust.imp.use-crate-self-super` · works; `rust.imp.use-groups-and-aliases` (a nested group drops
  the whole `use`) · not built · code `imports.rs` · corrects code-intelligence.md:898.
- `rust.imp.module-path-conventions-only` (`mod` and `#[path]` not followed) · not built ·
  corrects code-intelligence.md:552 ("module tree").
- `rust.imp.external-registry-crates` (no outside answer except `std`, `core`, `alloc`) · not built
  · corrects code-intelligence.md:554-556.
- `rust.imp.crate-root-of-binaries`, `rust.imp.crate-root-outside-src`, `rust.def.lifetimes`,
  `rust.def.loop-labels` · known failure · fixtures `rust/crate-root-of-binaries/`,
  `rust/crate-root-outside-src/`, `rust/lifetimes.rs`, `rust/loop-labels.rs`.
- `rust.card.str-chars`, `rust.card.iterator-count` · works · code-intelligence.md:403-405.

## Highlight-only (`highlight-only.md`)

- `md.hl.rendered-fence-highlighting` (fence names in any case; `C` is C) · works ·
  code-intelligence.md:298-300.
- `md.hl.block-query-only` · works (known limit) · corrects code-intelligence.md:1057
  ("highlighted as source" implies inline syntax).

## General statements a reader of navigation needs

Statements from code-intelligence.md that apply to every language. Skip anything that
`every-language.md` already has as a row. These are listed under Handoffs with their target page.

## Considered and left out

- code-intelligence.md:247-253: detection order and size limits. `every-language.md` rows
  `all.hl.extension-detection`, `all.hl.shebang-detection` and `all.hl.size-and-line-limits`
  already have them. Duplicate.
- code-intelligence.md:268-272: highlight caches. An internal budget, stated in code (`highlight.rs`).
- code-intelligence.md:409-415, 446-473, 492-508: general documentation-excerpt rules. Duplicates
  `every-language.md` Documentation rows (`all.doc.*`). The phrase lists and margin rules are
  stated by unit tests `documentation_distinguishes_notices_from_descriptions` and
  `documentation_recognizes_generated_file_statements_and_tags`.
- code-intelligence.md:478-483: Python keeps a description that starts with `Type:`. Code
  (`documentation.rs`) states it. Fine detail of `py.doc.tool-directives`.
- code-intelligence.md:489-491: `preserve`/`resolution-mode` order. Code: `documentation.rs:379`.
- code-intelligence.md:510-521 (requirement): parser limits (500 ms, depth 256, 100,000 names,
  1,024 imports, 512-byte identifiers, 1 GiB, partial index). The reader-visible part is already
  in `all.def.skipped-file-marks-side-incomplete`, `all.def.identifier-limits` and
  `all.imp.incomplete-index-downgrades`. The numbers are in code (`navigation.rs` budgets).
  The 1 GiB side ceiling is a limit a reader can hit: handed off to `using.md` below.
- code-intelligence.md:522-526: glibc trim. Implementation; test `navigation_idle_memory`.
- code-intelligence.md:601-624, 649-676: C++ owner, namespace, directive and macro rules. These
  are mechanism for `cpp.def.grouped-condition-declarator` only (`extract/conditions/aliases.rs`,
  tests in `navigation_sources.rs`). They also read as general lookup, which is false (see the new
  C++ row).
- code-intelligence.md:620-622: class-template inline methods and template-template parameters.
  No test or row was found, and they serve only the condition check. Dropped; unsure, see final
  message.
- code-intelligence.md:631-648 (except 638-640): callback typedef retry mechanism.
  `navigation_sources.rs` tests `nested_callback_typedefs_keep_separate_parameters_and_aliases`,
  `omitting_a_failed_suffix_preserves_callbacks_in_the_parameter_list` and
  `unverified_typedef_suffix_does_not_introduce_a_parameter` state it.
- code-intelligence.md:690-697: the `=` retry and blanking of `&`. Tests `cpp_reference_init_captures_in_braces`
  and `cpp_direct_captures_across_recovery_nodes` state it.
- code-intelligence.md:722, 729-730, 735-736, 740-741, 762-766: C# fine points (`this.name` in
  queries, getter reading `value`, assembly access, nested type wins, type-argument order,
  original spelling shown). Code `resolve/cs.rs`, `csharp.rs`, and the tests named above.
- code-intelligence.md:840-854, 860-884: JavaScript write-tracking mechanism. `extract.rs`
  (around 984 and 1398) and the `lexical_bindings.rs` tests state it.
- code-intelligence.md:886-887: "yet to measure" hints. History or plan; the roadmap owner decides.
- code-intelligence.md:889-891: per-snapshot index reuse. Implementation.
- code-intelligence.md:893-906: import coverage table. Every row maps to the language rows above.
  The table goes.
- code-intelligence.md:913-916: why languages differ in level. Reasoning about cost. Dropped as
  history; the levels themselves are handed off.
- code-intelligence.md:1063-1070: C# and PHP summaries. Duplicate the language pages' opening
  paragraphs.
- measurements.md:928-929: in two measured sets, lists omitted the expected replacement behind a
  computed key. This predates the "computed key affects every public property" rule
  (code-intelligence.md:882, test `javascript_computed_class_keys_can_replace_public_methods`).
  History. If it still happens, it is a known failure on `js.mem.computed-call-writes` and needs
  a fixture first.
- measurements.md:1003-1012: comma-separated `using` declarations give a list with the right
  target second, in the condition check only. Covered by the "list when unknown" clause of
  `cpp.def.grouped-condition-declarator`. Counts are history.
- ui.md:541-549: excerpt formatting. `every-language.md` rows `all.doc.markdown-blocks`,
  `all.doc.inline-markup` and `all.doc.param-return-throws-tags`, plus `java.doc.javadoc-inline-tags`
  and `php.doc.phpdoc-tags-literal`. Client test `formattedExamples`.
- viewer-api.md:151-152: PHP link columns start after `$`. A client contract, stated in
  `extract.rs`. The reader-visible part is `php.def.class-qualifier-vs-variable`.
- roadmap.md:68-73: a PHP Composer sample in the measurement plan. Not a navigation row; for the
  roadmap/budgets owner.

## Handoffs

- **parser-support.md** (opening): "When the parser cannot settle a name it gives a list, even of
  one; it jumps only where the code says which declaration is meant (local scope, the same file,
  the same package, an import)". Type: requirement. Link D3, do not restate it.
  Source: code-intelligence.md:561-564, 573-577.
- **parser-support.md**: the status column's meaning (works / known failure / not built) and
  that fixtures under `crates/server/tests/navigation/` decide a row's status. Type: product.
  Source: this spec. Do not restate the marker table from the fixture README; link to it.
- **parser-support.md**: correct the old "same package" list to the languages that have it: Go,
  Java, PHP, and C# through namespaces. Kotlin and Swift are not parsed. Type: product.
  Source: code-intelligence.md:549-550.
- **requirements.md**: "A member access (`x.get()`) never jumps on spelling alone. It lists,
  except through `self`/`this` in the enclosing type. A declared receiver type only orders the
  list. Reason: a confident jump to an unrelated `get` on a library type costs trust." Type:
  requirement + reason. Source: code-intelligence.md:566-571 (correct "type hint identifies" to
  "orders"), 909-910.
- **requirements.md**: "An import that points outside the repository is a correct answer, not a
  failure, and shows the import line". Type: requirement. Source: code-intelligence.md:554-556.
  Which languages produce it is on `every-language.md` `all.imp.outside-answer`.
- **requirements.md**: language goals. First class: Rust, TypeScript/JavaScript (JSX), Python, Go,
  C, C++, Java, C#, PHP. Navigate: Kotlin, Swift, Ruby, Zig, Lua (not built; no grammar). Highlight:
  JSON, TOML, YAML, HTML, CSS, SQL (SQL not built), shell. Rendered: Markdown. Keep the level
  definitions without folding, outlines or go-to-implementation as current. Type: requirement.
  Source: code-intelligence.md:1042-1059, 1060-1062.
- **requirements.md**: "Grammars and queries ship in the executable; reading a language needs
  no toolchain (no JDK, no Cargo)". Type: requirement. Source: code-intelligence.md:1036-1038,
  1072-1073. This may already be covered by AGENTS.md "zero setup"; if so, link instead.
- **using.md** (reading and navigating code): what a reader can expect. The parser follows
  locals, functions, types with distinct names, and imports. `x.load()` gives a list. Generated
  code and dependencies outside the snapshot are not seen. Badges are **Scoped**, **Resolved**
  and **Best matches**; Best matches always asks you to choose. Type: product.
  Source: code-intelligence.md:918-925.
- **using.md**: Where used lists uses with the same spelling, changed files first, narrowed to
  its scope for a local. Homonyms appear, and an import alias can hide a use. Type: product.
  Source: code-intelligence.md:929-930, 910-911.
- **using.md**: a lookup that reaches name search while indexing runs says the list may be
  incomplete, and a side whose index is incomplete is marked. Type: product.
  Source: code-intelligence.md:563-564, 515-517.
- **using.md** (limit): navigation on one side stops at an estimated 1 GiB of index, and the side
  is then marked incomplete. Type: limit. Source: code-intelligence.md:513. A grep for the constant
  found nothing under `crates/intelligence` or `crates/server`. Confirm it exists in the code
  before writing it; if it does not, drop the item.
- **planned.md**: go to implementation, including that structural interfaces (Go, TypeScript)
  need separate evidence. Type: unbuilt. Source: code-intelligence.md:932-934, ui.md:608. Only if
  the roadmap owner keeps it as decided.

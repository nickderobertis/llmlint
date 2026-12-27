import type { HistoryConversation, HistoryDiff, HistoryRun, RuleDefinition, RuleSet } from "@llmlint/sdk/types";
import type { Example, RuleExamples, TestSuite } from "@llmlint/test-sdk/types";
import {
  caseRun,
  commit,
  conversation,
  daysAgo,
  evaluationsOf,
  expects,
  filePatch,
  NOW,
  outcome,
  ownRules,
  place,
  repo,
  rule,
  run,
  SHARED,
  suite,
  violation,
} from "./build.ts";
import { example, testExample } from "./documents.ts";
import { type CaseLint, caseKey, type FixtureHistory, source } from "./history.ts";

/** The committed example documents as one history: five runs, two suite runs and two other sources. */
export function exampleHistory(): FixtureHistory {
  const runs = [
    example("history-run"),
    example("history-run.errored"),
    example("history-run.ignored"),
    example("history-run.outcomes-only"),
    example("history-run.skipped"),
  ];
  const diff = example("history-diff");
  const notKept = example("history-diff.not-kept");
  const told = example("history-conversation");
  const unreachable = example("history-conversation.unreachable");
  const suites = [testExample("test-suite"), testExample("test-suite.errored")];
  const lint = testExample("test-lint");
  const older = testExample("test-lint.older-llmlint");
  const [lintDiff, lintTold] = [testExample("test-lint.diff"), testExample("test-lint.conversation")];
  const judged = testExample("test-evaluations");
  return {
    now: NOW,
    runs,
    diffs: { [diff.run]: diff, [notKept.run]: notKept },
    conversations: { [told.run]: [told], [unreachable.run]: [unreachable] },
    declared: [],
    discovery: example("history-list").discovery,
    links: "ready",
    tests: {
      state: "available",
      version: "0.3.0",
      needs: null,
      suites,
      evaluations: judged.evaluations.map((each) => ({ rule: judged.rule, ...each })),
      wordings: judged.versions.map(({ digest, description }) => ({ rule: judged.rule, digest, description })),
      lint: {
        [caseKey(lint.suite, lint.case)]: {
          // llmlint-test gives llmlint's documents as llmlint wrote them.
          run: lint.run as unknown as HistoryRun,
          diff: lintDiff.diff as unknown as HistoryDiff,
          conversations: [lintTold.conversation as unknown as HistoryConversation],
        },
        [caseKey(older.suite, older.case)]: { unavailable: "older-llmlint", needs: older.needs ?? "" },
      },
      discovery: testExample("test-suites").discovery,
    },
  };
}

const [STOREFRONT, BILLING, DOCS] = [repo("storefront"), repo("billing"), repo("docs")];
const own = ownRules("storefront");

/** The rules most of the workshop's runs are judged by. */
export const RULES = {
  errors: rule(
    SHARED,
    "errors_name_next_action",
    "An error a person can meet says what went wrong and what that person can do next.",
    14,
    {
      files: { include: ["src/**"], exclude: ["**/*.test.*"] },
      overrides: [{ field: "judges", source: own, line: 6, url: `${own.url}#L6` }],
    },
  ),
  buttons: rule(SHARED, "buttons_have_labels", "Every button says what it does.", 22),
  plain: rule(SHARED, "copy_is_plain", "Text a shopper reads uses everyday words.", 30),
  comments: rule(SHARED, "comments_explain_why", "A comment gives the reason, not what the code does.", 38),
  secrets: rule(SHARED, "no_secrets_in_code", "No key, token or password is written in the code.", 46),
  links: rule(SHARED, "links_name_destination", "Link text says where the link goes.", 54),
  money: rule(own, "money_is_exact", "An amount of money is never held as a float.", 5),
  images: rule(own, "images_have_alt", "A picture that means something says what it shows.", 12),
} satisfies Record<string, RuleDefinition>;

/** The wording `errors_name_next_action` had before version 2.1.0. */
export const OLD_ERRORS = rule(SHARED, "errors_name_next_action", "An error says what went wrong.", 14);

export const PAYMENT = "src/checkout/payment.tsx";

/** The diff of the run with every outcome: an edited message, a retry button and a renamed amount. */
export const PAYMENT_PATCH = filePatch(
  PAYMENT,
  {
    before: 44,
    after: 44,
    section: "export async function pay(card: Card) {",
    lines: [
      "   const result = await charge(card);",
      "-  if (!result.ok) return;",
      "+  if (!result.ok) {",
      "+    setRetry(true);",
      '+    track("card_declined");',
      '+    showError("Payment failed");',
      "+    return;",
      "+  }",
      "   showReceipt(result);",
    ],
  },
  {
    before: 80,
    after: 85,
    lines: [
      "   <Panel>",
      "-    <Total amount={cart.total} />",
      "+    <Total amount={order.due} currency={order.currency} />",
      "+    {retry && <button onClick={charge}><RetryIcon /></button>}",
      "   </Panel>",
    ],
  },
);

/** One file in each language whose colours are checked, and one no grammar knows. */
export const LANGUAGES_PATCH = [
  filePatch("src/limits.ts", {
    before: 1,
    after: 1,
    lines: [
      ' import { cart } from "./cart";',
      "-const limit = 20;",
      "+const limit = 50;",
      " export function full() {}",
    ],
  }),
  filePatch("src/limits.rs", {
    before: 1,
    after: 1,
    lines: [
      " use crate::cart;",
      "-const LIMIT: u32 = 20;",
      "+const LIMIT: u32 = 50;",
      ' fn full() -> &\'static str { "full" }',
    ],
  }),
  filePatch("src/limits.py", {
    before: 1,
    after: 1,
    lines: [" from cart import lines", "-def limit(): return 20", "+def limit(): return 50", ' NAME = "limit"'],
  }),
  filePatch("config/limits.yml", {
    before: 1,
    after: 1,
    lines: [" # How many lines a cart holds", "-limit: 20", "+limit: 50", ' name: "cart"'],
  }),
  filePatch("docs/limits.md", {
    before: 1,
    after: 1,
    lines: [" # Limits", "-A cart holds `20` lines.", "+A cart holds `50` lines.", " See [the cart](cart.md)."],
  }),
  filePatch("data/limits.unknownkind", {
    before: 1,
    after: 1,
    lines: [" const kept", "-const limit = 20", "+const limit = 50"],
  }),
].join("");

/** A path as git writes it, which quotes one that is not all ASCII. */
const asGit = (path: string) => (path.includes("é") ? `"${path.replace("é", "\\303\\251")}"` : path);
const sides = (path: string) => [asGit(`a/${path}`), asGit(`b/${path}`)] as const;

/**
 * Files as git writes one with no `---` or `+++` line, each under a plain name and one git quotes: its
 * part of the patch, the name to show, the one it moved from, and what is said in place of its lines.
 */
export const UNLINED: readonly { patch: string; path: string; from: string | undefined; said: string }[] = [
  ...["img/tea cup.png", "img/café.png"].map((path) => {
    const [a, b] = sides(path);
    return {
      patch: `diff --git ${a} ${b}\nindex d5d0b8b..4a27031 100644\nBinary files ${a} and ${b} differ\n`,
      path,
      from: undefined,
      said: "Binary file",
    };
  }),
  ...["bin/open.sh", "bin/café.sh"].map((path) => ({
    patch: `diff --git ${sides(path).join(" ")}\nold mode 100644\nnew mode 100755\n`,
    path,
    from: undefined,
    said: "No line changed",
  })),
  ...["docs/empty.md", "docs/café.md"].map((path) => ({
    patch: `diff --git ${sides(path).join(" ")}\nnew file mode 100644\nindex 0000000..e69de29\n`,
    path,
    from: undefined,
    said: "No line changed",
  })),
  ...[
    { from: "src/old.ts", path: "src/renamed.ts" },
    { from: "src/old é.ts", path: "src/renamed é.ts" },
  ].map(({ from, path }) => ({
    patch: `diff --git ${sides(from)[0]} ${sides(path)[1]}\nsimilarity index 100%\nrename from ${asGit(from)}\nrename to ${asGit(path)}\n`,
    path,
    from,
    said: "Moved, with no line changed",
  })),
];

/** A renamed identifier, a changed string, a block replaced whole, and one line with everything on it. */
export const WORDS_PATCH = filePatch(
  "src/words.ts",
  {
    before: 1,
    after: 1,
    lines: [" const cart = open();", "-const total = sum(cart.lines);", "+const amount = sum(cart.lines);", " show();"],
  },
  {
    before: 20,
    after: 20,
    lines: [" // message", '-fail("The cart is full.");', '+fail("The cart holds fifty lines.");', " done();"],
  },
  {
    before: 40,
    after: 40,
    lines: [
      " begin();",
      "-for (const line of lines) count += line.quantity;",
      "-render(count);",
      "+await store.save(snapshot);",
      "+emit(new Saved(id));",
      " end();",
    ],
  },
);

const LONG_LINE = `+const table = "${"0123456789".repeat(10_000)}";`;

/** A generated file of about 4 MB, a line of 100,000 characters, and a small file that is coloured. */
export function bigPatch(): string {
  const lines = Array.from(
    { length: 62_000 },
    (_, index) => `+export const entry${index} = lookup("generated entry ${index}", ${index});`,
  );
  return [
    filePatch("src/small.ts", { before: 1, after: 1, lines: [" const first = 1;", "+const second = 2;"] }),
    filePatch("src/table.ts", { before: 1, after: 1, lines: [" // table", LONG_LINE] }),
    filePatch("src/generated.ts", { before: 0, after: 1, lines }),
  ].join("");
}

export const CART_ROW = "src/cart/CartRow.tsx";

const CART_ROW_PATCH = filePatch(CART_ROW, {
  before: 11,
  after: 11,
  lines: [
    " <Row>",
    "   <Name>{item.name}</Name>",
    "+  <button onClick={remove}><BinIcon/></button>",
    "   <Price amount={item.price} />",
    "+  <button onClick={save}>Save for later</button>",
    " </Row>",
  ],
});

const CHARGE_PATCH = filePatch("src/cards/charge.ts", {
  before: 17,
  after: 17,
  lines: [
    " const result = await charge(card);",
    " if (result.declined) {",
    '-  fail("Card declined.");',
    '+  fail("Card declined. Try another card.");',
    " }",
    " return receipt(result);",
  ],
});

const REFUND_PATCH = filePatch("src/refunds/refund.ts", {
  before: 28,
  after: 28,
  lines: [
    " const invoice = await find(id);",
    " if (!invoice) {",
    "-  return null;",
    '+  return fail("Something went wrong");',
    " }",
    " return refund(invoice);",
  ],
});

/** A path of exactly 200 characters. */
export const LONG_PATH = `src/${"a-long-folder-name/".repeat(10)}${"m".repeat(3)}.ts`.padEnd(200, "x").slice(0, 200);

const SPAN_PATCH = filePatch(LONG_PATH, {
  before: 3,
  after: 3,
  lines: [
    " export function advise() {",
    "+  const message = [",
    '+    "Your card was declined.",',
    '+    "Try another card.",',
    "+  ];",
    " }",
  ],
});

const markOf = (path: string, line: number) => place(path, line);

/** The lint run and diff behind a case. */
function lintOf(
  name: string,
  repository: string,
  of: RuleDefinition,
  result: "pass" | "fail",
  patch: string,
  timestamp: string,
): CaseLint {
  const made = run({
    id: `lint-${name}`,
    timestamp,
    repository,
    rules: [of, RULES.secrets],
    outcomes: [
      outcome(of, result, `What llmlint said of ${name}`, {
        violations: result === "fail" ? [violation(/^\+\+\+ b\/(.*)$/m.exec(patch)?.[1] ?? "", 1, "Named here")] : [],
      }),
      outcome(RULES.secrets, "pass", "No secret is added."),
    ],
    patch,
  });
  const told = example("history-conversation");
  return { ...made, conversations: [{ ...told, run: made.run.id, conversation: conversation([of]) }] };
}

/** The suite runs of the workshop: the newest with a case of each kind, the ones before with one each. */
function workshopSuites(): { suites: TestSuite[]; lint: Record<string, CaseLint> } {
  const lint: Record<string, CaseLint> = {};
  const { buttons, errors, money, plain } = RULES;
  const icon = place(CART_ROW, 13, 13, "  <button onClick={remove}><BinIcon/></button>");
  const newest = suite("suite-newest", daysAgo(1), STOREFRONT, [
    caseRun(
      "names_the_way_on",
      expects(errors, "pass", {
        at: place("src/cards/charge.ts", [19, 9], [19, 40], "Card declined. Try another card."),
        rationale: "Names the cause and a way on.",
        said: "pass",
        why: "It names the cause and what to try.",
      }),
    ),
    caseRun(
      "icon_only_button",
      expects(buttons, "fail", {
        at: icon,
        rationale: "A bin icon alone gives the button no name.",
        said: "pass",
        why: "The bin icon makes the button’s purpose clear.",
      }),
    ),
    caseRun(
      "bare_failure_text",
      expects(errors, "fail", {
        at: place("src/refunds/refund.ts", 30, 30, '  return fail("Something went wrong");'),
        rationale: "Says neither what failed nor what to do next.",
        said: "fail",
        why: "“Something went wrong” gives neither cause nor way on.",
        violations: [violation("src/refunds/refund.ts", 30, "Say what failed and what to do.")],
        cited: [markOf("src/refunds/refund.ts", 30)],
      }),
    ),
    caseRun("price_with_code", expects(money, "pass", { said: null }), {
      status: "errored",
      reason: "its commit could not be found",
      lint_run: null,
      conversations: [],
    }),
    caseRun(
      "advice_over_lines",
      expects(errors, "pass", {
        at: place(LONG_PATH, [5, 5], [6, 23], '"Your card was declined.",\n    "Try another card."'),
        said: "pass",
        why: "Both lines give the shopper advice.",
      }),
    ),
    caseRun(
      "passes_for_another_reason",
      expects(plain, "pass", {
        at: place(CART_ROW, 15, 15, "  <button onClick={save}>Save for later</button>"),
        placed: false,
        said: "pass",
        why: "The change holds no long word.",
      }),
    ),
    caseRun("reader_gave_up", expects(plain, "pass", { said: "pass", why: "Everyday words." }), {
      status: "errored",
      passed: false,
      reason: "the reason’s judge gave no answer",
      conversations: [{ index: 0, rules: [plain.id], state: "not-recorded" }],
    }),
    caseRun("refusal_without_places", expects(errors, "fail", { said: "fail", why: "No way on is given." })),
  ]);
  const earlier = suite("suite-wrong-line", daysAgo(15), STOREFRONT, [
    caseRun(
      "icon_only_button",
      expects(buttons, "fail", {
        at: icon,
        placed: false,
        rationale: "A bin icon alone gives the button no name.",
        said: "fail",
        why: "“Save for later” does not say which item.",
        violations: [violation(CART_ROW, 15, "“Save for later” does not say which item.")],
        cited: [markOf(CART_ROW, 15)],
      }),
    ),
  ]);
  const before = Array.from({ length: 30 }, (_, index) =>
    suite(`suite-${index + 1}`, daysAgo(20 + index * 6), index % 3 === 0 ? BILLING : STOREFRONT, [
      caseRun(`float_total_${index + 1}`, expects(money, "fail", { said: "fail", why: "The total is a float." })),
    ]),
  );
  const patches: Record<string, [RuleDefinition, "pass" | "fail", string]> = {
    names_the_way_on: [errors, "pass", CHARGE_PATCH],
    icon_only_button: [buttons, "pass", CART_ROW_PATCH],
    bare_failure_text: [errors, "fail", REFUND_PATCH],
    advice_over_lines: [errors, "pass", SPAN_PATCH],
    passes_for_another_reason: [plain, "pass", CART_ROW_PATCH],
    reader_gave_up: [plain, "pass", CART_ROW_PATCH],
    refusal_without_places: [errors, "fail", REFUND_PATCH],
  };
  for (const [name, [of, result, patch]] of Object.entries(patches)) {
    lint[caseKey(newest.id, name)] = lintOf(name, STOREFRONT, of, result, patch, newest.started);
  }
  lint[caseKey(earlier.id, "icon_only_button")] = lintOf(
    "icon_only_button",
    STOREFRONT,
    buttons,
    "fail",
    CART_ROW_PATCH,
    earlier.started,
  );
  return { suites: [newest, earlier, ...before], lint };
}

/** Every evaluation of `errors_name_next_action` in the workshop, newest first: its repository, days ago, outcome and wording. */
export const ALTERNATING: readonly { repository: string; days: number; result: "pass" | "fail"; old: boolean }[] = [
  { repository: STOREFRONT, days: 1.2, result: "fail", old: false },
  { repository: BILLING, days: 1.5, result: "pass", old: false },
  { repository: DOCS, days: 2, result: "pass", old: true },
  { repository: STOREFRONT, days: 2.2, result: "pass", old: false },
  { repository: STOREFRONT, days: 2.5, result: "fail", old: false },
  { repository: BILLING, days: 3, result: "pass", old: true },
  { repository: STOREFRONT, days: 4, result: "pass", old: true },
  { repository: BILLING, days: 5, result: "fail", old: true },
];

/** How many evaluations `links_name_destination` has, and how many are within 90 days. */
export const PAGED = { total: 260, days: (index: number) => 10 + index * 0.7 };

/** Runs that each show something of their own, by id. */
export const RUN = {
  six: "run-six-outcomes",
  languages: "run-languages",
  words: "run-words",
  big: "run-big-diff",
  ten: "run-ten-failures",
  many: "run-113-rules",
  dozen: "run-12-rules",
  whole: "run-whole-files",
} as const;

/** Made-up work in three repositories, with a run for each thing a view has to show. */
export function workshopHistory(): FixtureHistory {
  const { errors, buttons, plain, comments, secrets, links, money, images } = RULES;
  const made = [
    run({
      id: RUN.six,
      timestamp: daysAgo(0.2),
      repository: STOREFRONT,
      rules: [secrets, errors, buttons, plain, comments, links, money, images],
      outcomes: [
        outcome(secrets, "pass", "No key is added."),
        outcome(buttons, "fail", "The retry button holds only an icon, so it has no name.", {
          violations: [violation(PAYMENT, 87, "Give the button a name.")],
          conversations: [1],
        }),
        outcome(plain, "errored", null, { conversations: [2] }),
        outcome(comments, "ignored", "Suppressed at payment.tsx:48: generated header."),
        outcome(links, "not_relevant", "The change adds no link."),
        outcome(money, "pass", "The amount stays in minor units."),
        outcome(images, "skipped"),
        outcome(errors, "fail", "“Payment failed” does not say what the shopper can do next.", {
          violations: [
            violation(PAYMENT, 48, "Say what the shopper can do, such as trying another card."),
            violation("README.md", 14, "The guide shows the same bare message."),
          ],
        }),
      ],
      patch: PAYMENT_PATCH,
      rest: {
        errors: ["agent “default”: the judge did not answer within 300 seconds"],
        conversations: [
          conversation([errors, secrets]),
          conversation([buttons]),
          conversation([plain], "not-recorded"),
        ],
      },
    }),
    run({
      id: RUN.languages,
      timestamp: daysAgo(0.3),
      repository: DOCS,
      rules: [secrets],
      outcomes: [outcome(secrets, "pass", "No key is added.")],
      patch: LANGUAGES_PATCH,
    }),
    run({
      id: RUN.words,
      timestamp: daysAgo(0.4),
      repository: DOCS,
      rules: [plain],
      outcomes: [
        outcome(plain, "fail", "“holds fifty lines” is not how people say it.", {
          violations: [violation("src/words.ts", 21, "Say how many more fit.")],
        }),
      ],
      patch: WORDS_PATCH,
    }),
    run({
      id: RUN.big,
      timestamp: daysAgo(0.5),
      repository: DOCS,
      rules: [secrets],
      outcomes: [outcome(secrets, "pass", "No key is added.")],
      patch: bigPatch(),
    }),
    run({
      id: RUN.whole,
      timestamp: daysAgo(0.6),
      repository: BILLING,
      rules: [secrets],
      outcomes: [outcome(secrets, "pass", "No key is held.")],
    }),
  ];
  const dozens = [SHARED, own, ownRules("docs")];
  const many = Array.from({ length: 113 }, (_, index) =>
    rule(
      dozens[index % 3] ?? SHARED,
      `rule_${String(index + 1).padStart(3, "0")}`,
      `What rule ${index + 1} asks.`,
      100 + index,
    ),
  );
  const outcomeAt = (index: number) =>
    (["fail", "pass", "pass", "not_relevant", "pass", "skipped", "pass", "ignored"] as const)[index % 8] ?? "pass";
  const ruled = (id: string, days: number, rules: RuleDefinition[]) =>
    run({
      id,
      timestamp: daysAgo(days),
      repository: DOCS,
      rules,
      outcomes: rules.map((each, index) => outcome(each, outcomeAt(index), `Why ${each.name}.`)),
      patch: LANGUAGES_PATCH,
    });
  made.push(ruled(RUN.many, 0.7, many), ruled(RUN.dozen, 0.8, many.slice(0, 12)));
  made.push(
    run({
      id: RUN.ten,
      timestamp: daysAgo(0.9),
      repository: STOREFRONT,
      rules: many.slice(0, 14),
      outcomes: many.slice(0, 14).map((each, index) =>
        outcome(each, index < 10 ? "fail" : "pass", `Reason ${index + 1} of ${each.name}.`, {
          violations: index < 10 ? [violation(PAYMENT, 48, `Wrong for reason ${index + 1}.`)] : [],
        }),
      ),
      patch: PAYMENT_PATCH,
    }),
  );
  ALTERNATING.forEach(({ repository, days, result, old }, index) => {
    const judged = old ? OLD_ERRORS : errors;
    made.push(
      run({
        id: `run-wording-${index + 1}`,
        timestamp: daysAgo(days),
        repository,
        rules: [judged],
        outcomes: [outcome(judged, result, `Reason of evaluation ${index + 1}.`)],
        patch: REFUND_PATCH,
      }),
    );
  });
  for (let index = 0; index < PAGED.total; index += 1) {
    made.push(
      run({
        id: `run-paged-${index + 1}`,
        timestamp: daysAgo(PAGED.days(index)),
        repository: index % 2 === 0 ? DOCS : BILLING,
        rules: [links],
        outcomes: [outcome(links, index % 5 === 0 ? "fail" : "pass", `Link reason ${index + 1}.`)],
        patch: LANGUAGES_PATCH,
      }),
    );
  }
  const { suites, lint } = workshopSuites();
  const rules = Object.values(RULES);
  return {
    now: NOW,
    runs: made.map((each) => each.run),
    diffs: Object.fromEntries(made.map((each) => [each.run.id, each.diff])),
    conversations: { [RUN.six]: [{ ...example("history-conversation"), run: RUN.six }] },
    declared: [
      {
        definition: rule(ownRules("handbook"), "page_states_audience", "A guide opens with who it is for.", 13),
        repositories: [repo("handbook")],
      },
    ],
    discovery: [source("local")],
    links: "ready",
    tests: {
      state: "available",
      version: "0.3.0",
      needs: null,
      suites,
      evaluations: evaluationsOf(suites, rules),
      wordings: rules.map(({ id, name, source: from, url, digest, description }) => ({
        rule: { id, name, source: from, url },
        digest,
        description,
      })),
      lint,
      discovery: [source("local")],
    },
  };
}

/** One rule judged 5,000 times within 90 days, over `repositories` repositories, one with a long name. */
export function busyHistory(evaluations = 5_000, repositories = 40): FixtureHistory {
  const names = Array.from({ length: repositories }, (_, index) =>
    index === 0 ? LONG_REPOSITORY : repo(`service-${String(index).padStart(2, "0")}`),
  );
  const { errors, money } = RULES;
  const runs = Array.from({ length: evaluations }, (_, index) => {
    const result = index % 9 === 0 ? "fail" : index % 7 === 0 ? "not_relevant" : "pass";
    return run({
      id: `run-busy-${index + 1}`,
      timestamp: daysAgo(0.1 + (index * 88) / evaluations),
      repository: names[index % names.length] ?? LONG_REPOSITORY,
      rules: [errors],
      outcomes: [outcome(errors, result, `Reason ${index + 1}.`)],
    }).run;
  });
  const suites = names.map((repository, index) =>
    suite(`suite-busy-${index + 1}`, daysAgo(1 + index * 2), repository, [
      caseRun(`busy_case_${index + 1}`, expects(money, "fail", { said: "fail", why: "A float." })),
    ]),
  );
  return {
    now: NOW,
    runs,
    diffs: {},
    conversations: {},
    declared: [],
    discovery: [source("local")],
    links: "ready",
    tests: {
      state: "available",
      version: "0.3.0",
      needs: null,
      suites,
      evaluations: evaluationsOf(suites, [money]),
      wordings: [],
      lint: {},
      discovery: [source("local")],
    },
  };
}

export const LONG_REPOSITORY = repo("a-service-whose-name-goes-on-for-longer-than-any-column-of-a-table-would-hold-it");

/** The same history with other sources beside this machine's: one that answers and one that cannot. */
export function withSources(history: FixtureHistory): FixtureHistory {
  const discovery = [
    source("local"),
    source("build-server", { more: true }),
    source("laptop-archive", {
      state: "unavailable",
      reason: "auth",
      missing_env: ["LAPTOP_ARCHIVE_ACCOUNT"],
      last_reached: "2026-07-03T18:00:00Z",
    }),
  ];
  const through = (index: number) => (index % 4 === 1 ? "build-server" : index % 4 === 3 ? "laptop-archive" : "local");
  return {
    ...history,
    discovery,
    runs: history.runs.map((each, index) => ({ ...each, discovered_by: through(index) })),
    tests: history.tests && {
      ...history.tests,
      discovery: [
        source("local"),
        source("test-archive", {
          state: "unavailable",
          reason: "rate-limited",
          retry_after_seconds: 600,
          last_reached: null,
        }),
      ],
      suites: history.tests.suites.map((each, index) => ({
        ...each,
        discovered_by: index % 2 === 0 ? "local" : "test-archive",
      })),
    },
  };
}

const COPY = ownRules("brand");

/** Three rules of an invented tea company, for a page that shows a chosen few of a longer rule set. */
export const BRAND_RULES: RuleSet = {
  schema_version: 1,
  repository: repo("brand"),
  sources: [COPY],
  agents: [{ name: "default", framing: "" }],
  rules: [
    rule(COPY, "say_the_flavour", "Name a flavour a person already knows.", 3, {
      files: { include: ["labels/**"], exclude: [] },
    }),
    rule(COPY, "give_time_and_heat", "Every brewing note has minutes and degrees.", 9, {
      files: { include: ["labels/*.md"], exclude: ["labels/draft-*"] },
    }),
    rule(COPY, "name_the_garden", "Say where the leaf grew, never only the country.", 15, {
      files: { include: ["labels/**"], exclude: [] },
    }),
    rule(COPY, "not_shown_here", "A rule the page leaves out.", 21),
  ],
};

const notes = filePatch("notes/todo.txt", { before: 1, after: 1, lines: [" todo", "+unrelated note"] });

/** The words a brand example's range covers. */
export const FAILING_WORDS = "Steep until it feels right.";

function brandExample(
  name: string,
  verdict: "pass" | "fail",
  words: string,
  rationale: string | undefined,
  ranged = true,
): Example {
  const patch = [
    notes,
    filePatch(
      `labels/${name}.md`,
      { before: 1, after: 1, lines: [" # Tea", "+A new label."] },
      { before: 20, after: 21, lines: [" ## To brew", "-Three minutes.", `+Pour. ${words}`, "+Then share.", " End."] },
    ),
  ].join("");
  const of = BRAND_RULES.rules.find((each) => each.name === name);
  const id = commit(`${name} ${verdict}`);
  return {
    rule_id: of?.id ?? null,
    rule: name,
    verdict,
    case: `${name} ${verdict}`,
    subject: "Change a label",
    repository: repo("brand"),
    commit: id,
    base: commit(`${id} base`),
    pull_request: null,
    url: `https://${repo("brand")}/commit/${id}`,
    files: ["notes/todo.txt", `labels/${name}.md`],
    patch,
    at: ranged ? [place(`labels/${name}.md`, [22, 7], [22, 6 + words.length], words)] : [],
    rationales: rationale === undefined ? [] : [rationale],
  };
}

/** A passing and a failing example of each of the three rules; the last rule's name no place and no reason. */
export const BRAND_EXAMPLES: RuleExamples = {
  schema_version: 1,
  examples: [
    brandExample("say_the_flavour", "pass", "Toasted hazelnut, then honey.", "Two flavours anyone can picture."),
    brandExample("say_the_flavour", "fail", "A soulful journey.", "It names no flavour."),
    brandExample("give_time_and_heat", "pass", "Three minutes at 80 °C.", "Anyone can follow it with a clock."),
    brandExample("give_time_and_heat", "fail", FAILING_WORDS, "A new drinker cannot follow it."),
    brandExample("name_the_garden", "pass", "Picked at Upper Marrow.", undefined, false),
    brandExample("name_the_garden", "fail", "From the finest estates.", undefined, false),
  ],
};

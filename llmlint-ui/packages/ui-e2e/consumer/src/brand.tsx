// Another product's page: three chosen rules with their examples, in its own look, from documents
// it was built with. It imports neither this package's stylesheet nor its transcript.
import "./brand.css";
import { createStaticSource, LlmlintDataProvider, type RenderLink } from "@llmlint/ui/data";
import { RuleSetView } from "@llmlint/ui/rules";
import { createStaticTestSource, LlmlintTestDataProvider, RuleExamples, type ShownExample } from "@llmlint/ui/tests";
import { query, show } from "./page.ts";

interface Handed {
  ruleSet: Parameters<typeof createStaticSource>[0]["ruleSet"];
  examples: Parameters<typeof createStaticTestSource>[0]["examples"];
}

// The journey hands the page its documents before it loads, as a build would have written them in.
const { ruleSet, examples } = (window as unknown as { handed: Handed }).handed;

const chosen = ["give_time_and_heat", "say_the_flavour", "name_the_garden"];
const renderLink: RenderLink = ({ href, children }) => (
  <a href={href} data-brand-link="">
    {children}
  </a>
);

function Slide({ example }: { example: ShownExample }) {
  return (
    <figure className="slide" data-verdict={example.verdict}>
      <figcaption>{example.verdict === "pass" ? "We write" : "We do not write"}</figcaption>
      <blockquote>{example.at[0]?.text ?? example.lines[0]?.lines.map((line) => line.text).join(" ")}</blockquote>
      <p>{example.rationales[0]}</p>
    </figure>
  );
}

const own = !query.has("default-look");

show(
  <LlmlintDataProvider source={createStaticSource({ ruleSet })} renderLink={renderLink}>
    <LlmlintTestDataProvider source={createStaticTestSource({ examples })}>
      <main>
        <h1>How we sound</h1>
        <RuleSetView
          rules={chosen}
          classNames={{ list: "guide" }}
          renderRule={(rule) => (
            <article className="card" aria-label={rule.name}>
              <h2>{rule.description}</h2>
              <RuleExamples
                rule={rule.id}
                {...(own ? { renderExample: (example: ShownExample) => <Slide example={example} /> } : {})}
              />
              {rule.url ? renderLink({ href: rule.url, children: "Read the full rule" }) : null}
            </article>
          )}
        />
      </main>
    </LlmlintTestDataProvider>
  </LlmlintDataProvider>,
);

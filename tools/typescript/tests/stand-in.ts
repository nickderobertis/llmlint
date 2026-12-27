// A made-up program for the suites here to ask, run as `bun stand-in.ts <command> …`: it lists
// notes, says what it was asked, and refuses or misbehaves when told to.
const [command, ...args] = process.argv.slice(2);
const HELP: Record<string, string> = {
  notes: `Ask about notes

Usage: standin notes [OPTIONS] [ID]
       standin notes <COMMAND>

Commands:
  list  The notes
  one   One note, whole:
          with its words
  help  Print this message

Options:
  -h, --help  Print help
`,
  list: `Usage: standin notes list [OPTIONS]

Options:
      --tag <TAG>        Only these
      --discovered-by <NAME>
          Only what came through this, unlike --all
  -v, --verbose  More of each
  -h, --help     Print help
`,
  one: "Usage: standin notes one [OPTIONS] --by <NAME> <ID> <INDEX>\n\nOptions:\n  -h, --help  Print help\n",
};

const said = process.env.STAND_IN_SAYS;
if (args.includes("--help")) console.log(HELP[args[0] ?? ""] ?? HELP[command ?? ""]);
else if (said === "refusal") {
  process.stderr.write("standin: error: there is no such note\n\n");
  process.exitCode = 2;
} else if (said === "nothing") process.exitCode = 3;
else if (said === "signal") process.kill(process.pid, "SIGKILL");
else console.log(said ?? JSON.stringify({ asked: process.argv.slice(2) }));

export {};

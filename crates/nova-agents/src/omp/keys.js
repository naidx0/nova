// Runs in each session of OMP as it begins, so that no key stands in for a plan there. OMP finds these no more, wherever they
// lay. What the agent runs still finds them: its shell gets what the system gave.
for (const name of ["ANTHROPIC_API_KEY", "ANTHROPIC_OAUTH_TOKEN", "ANTHROPIC_FOUNDRY_API_KEY"]) delete process.env[name];

export default omp => {
	// The key of xAI goes on for xAI. SuperGrok, which is a plan, would borrow it once its sign-in has ended.
	omp.on("session_start", (_, { modelRegistry }) => {
		const { keys } = modelRegistry.authStorage;
		if (keys.source("xai")?.kind === "env") keys.setRuntime("xai", process.env.XAI_API_KEY);
		delete process.env.XAI_API_KEY;
	});
	// A command goes on behind the turn after a minute, and ended after five when its model asked for no time. An hour is the
	// most that OMP counts. Not without an end: Nova does not find each of them in the list of what runs, say one behind a
	// `cd`, and then nobody could stop it. A smaller `tools.maxTimeout` of the person still wins. A service has no such time,
	// and one in a terminal of its own stays in front.
	omp.on("tool_call", ({ toolName, input }) => {
		if (toolName !== "bash" || input.timeout !== undefined || input.name || input.pty) return;
		return { input: { ...input, timeout: 3600 } };
	});
};

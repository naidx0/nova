// Runs in each session of OMP as it begins, so that no key stands in for a plan there. OMP finds these no more, wherever they
// lay. What the agent runs still finds them: its shell gets what the system gave.
for (const name of ["ANTHROPIC_API_KEY", "ANTHROPIC_OAUTH_TOKEN", "ANTHROPIC_FOUNDRY_API_KEY"]) delete process.env[name];

// The key of xAI goes on for xAI. SuperGrok, which is a plan, would borrow it once its sign-in has ended.
export default omp => omp.on("session_start", (_, { modelRegistry }) => {
	const { keys } = modelRegistry.authStorage;
	if (keys.source("xai")?.kind === "env") keys.setRuntime("xai", process.env.XAI_API_KEY);
	delete process.env.XAI_API_KEY;
});

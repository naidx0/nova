# Work as a team

Open a fresh session in a project with a Git folder. Choose the agent you want to use, then choose **Work as a team** from the **+** menu. Write one goal, such as “Reduce the time to open the search results.” Give Nova a command that measures it in the project, such as `python measure.py`.

The command runs in a copy of the project. It must exit successfully and print a finite number by itself on the last line. Pick whether a lower or higher score wins. For a time in milliseconds, choose **Lower** and enter a target such as `250`. A score of exactly 250 counts. Leave the target empty to keep improving until a limit.

Choose the number of agents and the total number of attempts. Your selected model fills the team by default. If other agents are available on this computer, press the model name at the top of the form. Each agent you add takes one place and uses its own default model. The remaining places use the model you chose for the session. You can include [an ACP agent you added](connections.md#add-an-agent).

Each agent begins with its own copy. Nova measures the starting point before asking any agent to work. If that score meets the target, nobody starts. Otherwise the agents take roles, share findings and use the best measured copy as the starting point for another try. Only the check can award a score.

A connected program on this computer opens in the worker's copy. Relative file names and the project folder it gets from Nova point there. A service on another computer cannot see this copy, so workers use connections on this computer. A change to an outside service still takes effect there, even if you discard the files.

## Set limits

- **Attempts** apply to the whole team. Checking the starting point costs no attempt. A failed or interrupted attempt counts and cannot win.
- **Minutes** start on the computer doing the work and include the starting check and time spent waiting for work.
- **Without improvement** counts scored attempts that tie or fall behind the best. An improvement starts that count over.
- **Plan share** follows the usage the agent reports. A share below 100% requires a current usage report from each agent before the team starts. Workers using the same agent share its meter. The default of 100% lets an agent without reports work within the time and attempt limits. A report can arrive after a request has finished, so a percentage cannot guarantee a spending cap.

Name the files or folders used to measure the work if you want Nova to reject attempts that change them. Use paths relative to the project. A separate final command can measure the winning copy again. Use only commands and projects you trust. Copies keep the work separate but still run on this computer.

If Nova cannot start the team, choose **Edit team** to change the checks or limits. If the first measurement fails, **Edit team** opens a fresh draft in the same project on the computer where you started it. The failed session stays available. Only **Start team** runs the edited check. The conversation keeps its own draft.

## Follow the work

The session shows your goal, the best score and each agent's current work. Open an agent's row to see its conversation. During a run, send a short instruction to guide the workers. Team instructions use plain text. **Stop** ends the team. Once the team finishes, review the changes in its winning copy before bringing them into your project.

If the engine ends in the middle of an attempt, Nova keeps its number spent and the last verified best. The workers recover instructions still in their queues, including ones you sent to a single worker. Nova won't repeat an interrupted first or final check. **Final check incomplete** means the best score comes from an earlier measurement.

When sharing a project **From now**, invite people to the team session. Worker conversations stay private because each worker starts with the original goal.

## Reproduce the scheduling example

Run this from the root of the native project with Rust, Git, Python and cargo-nextest installed.

```sh
cargo nextest run --locked -p nova-host --test all -E 'test(swarm_board_a_team_beats_one) | test(swarm_board_sharing_beats_either_specialist)' --no-capture
```

The check schedules six jobs of lengths 2, 3, 4, 5, 6 and 8 on two machines. Python measures when the slower machine finishes. Each run starts at 23 and gets two attempts.

One worker moves jobs. A second knows how to exchange a pair of jobs. The test kills the engine after the first attempt and checks that the second worker can use the saved result. It checks the scores, assignment files, attempt history and original project. The comparison also runs each strategy alone, both workers without the handoff, and a single worker with both strategies. The last can match the team. This example measures the value of sharing the best result on this task.

### Two workers with the same choices as one

The second example assigns eight square tiles to two rendering machines. Each tile costs its area, from 1 to 64 units. All seven runs begin at 183 units on the slower machine. A worker can move one tile or swap two. All runs get two measured attempts.

```sh
cargo nextest run --locked -p nova-host -E 'test(swarm_board_live_suggestions) | test(swarm_render_strategies)' --no-capture
```

A worker choosing the best immediate edit reaches 119 and then 105. With the second worker's suggestions, the first can choose a different edit worth 134. The test kills the engine there. The second worker recovers the saved copy and reaches 102, a perfectly even split. Starting over from the original copy gives 119. A single worker that plans both edits ahead can reach 102 too.

The smaller policy test tries all 254 starting assignments that still have room to improve. The team reached 102 for 180 of them, a worker choosing the best immediate move for 106, and a worker planning both edits for 182. A solo worker can continue from its own worse first edit while a teammate gets the best known copy. The tests include a case where that difference lets the solo worker win. It does not measure speed, cost or performance on a real project.

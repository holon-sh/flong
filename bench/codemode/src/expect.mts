// Runs each task's oracle (type-checked, as in setup D) on a fresh shop to get
// the expected answer or final state, and grades a run against it.

import { openSession, type Session } from "./server.mts";
import { execute } from "./setups.mts";
import { seed } from "./data.mts";
import { TASKS, normalize, extractAnswer, answersMatch, diffKeys, type Task } from "./tasks.mts";

export interface Expectation { answer?: unknown; state: ReturnType<typeof normalize> }

export async function expectations(): Promise<Map<string, Expectation>> {
  const out = new Map<string, Expectation>();
  for (const task of TASKS) {
    const s = await openSession();
    const r = await execute("D", task.oracle, s.client);
    if (r.isError) throw new Error(`oracle for ${task.id} failed: ${r.output}`);
    const answer = r.output.startsWith("=> ") ? r.output.slice(3).trim() : undefined;
    out.set(task.id, { answer, state: normalize(s.db, task) });
    await s.close();
  }
  return out;
}

export interface Grade { pass: boolean; answer?: string; expected?: unknown; wrongState: string[] }

export function grade(task: Task, exp: Expectation, s: Session, finalText: string): Grade {
  const state = normalize(s.db, task);
  const wrongState = diffKeys(state, exp.state);
  if (task.kind === "answer") {
    const answer = extractAnswer(finalText);
    return { pass: answersMatch(task, answer, exp.answer) && wrongState.length === 0, answer, expected: exp.answer, wrongState };
  }
  return { pass: wrongState.length === 0, wrongState };
}

export const SEED_STATE = () => normalize(seed());

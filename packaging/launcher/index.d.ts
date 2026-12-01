export type Target = "typescript" | "python" | "go";

export class Refused extends Error {}

export function check(tools: readonly object[]): void;

export function generate(target: Target, name: string, tools: readonly object[]): Record<string, string>;

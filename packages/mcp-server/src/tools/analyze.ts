import { existsSync } from 'node:fs';
import { z } from 'zod';
import { runHotspots } from '../cli-client.js';
import { recordSample, resolveRepoRoot, absPath } from '../sample-log/record.js';
import { fail, ok, type AnalyzeSummary, type ToolResult } from '../types.js';

export const name = 'hotspots_analyze';

export const description =
  'Get the current risk triage for a repo or subtree (snapshot mode, JSON). Use it before or ' +
  'during work to see which functions are active (recently touched) vs. quiet, ranked by ' +
  'activity risk within each group. Set allFunctions for a flat list of every function instead ' +
  'of triage buckets. Read-only; does not write a snapshot.';

export const shape = {
  path: z.string().describe('Repo root or subdirectory to analyze.'),
  minLrs: z.number().optional().describe('Minimum LRS threshold (--min-lrs).'),
  allFunctions: z.boolean().optional().describe('Flat array of all functions instead of triage buckets.'),
  coldStart: z.boolean().optional().describe('Pass --cold-start.'),
};

export const inputSchema = z.object(shape);
export type AnalyzeInput = z.infer<typeof inputSchema>;

/**
 * Max `lrs` reachable from the snapshot. The default triage only lists top functions for
 * non-ok buckets, so for triage output this is the max over those; allFunctions covers all.
 */
function maxLrs(output: any): number {
  let max = 0;
  const walk = (v: any) => {
    if (Array.isArray(v)) v.forEach(walk);
    else if (v && typeof v === 'object') {
      if (typeof v.lrs === 'number' && v.lrs > max) max = v.lrs;
      Object.values(v).forEach(walk);
    }
  };
  walk(output.triage ?? output.functions);
  return max;
}

/** The CLI triage buckets are active/quiet (activity-tier, not complexity). */
export function summarize(output: any): AnalyzeSummary {
  const t = output?.triage ?? {};
  return {
    activeCount: t.active?.count ?? 0,
    quietCount: t.quiet?.count ?? 0,
    maxLrs: maxLrs(output),
  };
}

export async function handler(raw: unknown): Promise<ToolResult> {
  const parsed = inputSchema.safeParse(raw);
  if (!parsed.success) return fail(parsed.error.issues.map((i) => i.message).join('; '));
  const input = parsed.data;

  const path = absPath(input.path);
  if (!existsSync(path)) return fail(`Path does not exist: ${path}`);
  // --no-persist: snapshots are immutable per commit, so re-sampling the same commit would
  // otherwise fail; the sample log is this tool's record, not .hotspots/snapshots.
  const args = ['analyze', path, '--format', 'json', '--no-persist'];
  if (input.minLrs !== undefined) args.push('--min-lrs', String(input.minLrs));
  if (input.allFunctions) args.push('--all-functions');
  if (input.coldStart) args.push('--cold-start');

  const res = await runHotspots(args, { cwd: path });
  if (res.json === undefined) {
    return fail(`hotspots analyze exited ${res.exitCode}: ${res.stderr.trim()}`);
  }
  const summary = input.allFunctions
    ? { ...summarize({}), maxLrs: maxLrs(res.json) }
    : summarize(res.json);
  await recordSample({
    tool: 'analyze',
    repoRoot: await resolveRepoRoot(path),
    input,
    output: res.json,
    summary,
  });
  return ok(res.json);
}

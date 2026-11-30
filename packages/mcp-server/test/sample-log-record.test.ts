import { describe, expect, it } from 'vitest';
import { headSha, resolveRepoRoot } from '../src/sample-log/record.js';
import { git, makeFixtureRepo } from './helpers.js';

describe('resolveRepoRoot / headSha caching', () => {
  it('returns the real repo root and HEAD sha, consistently across back-to-back calls', async () => {
    const repo = makeFixtureRepo();
    const expectedSha = git(repo, 'rev-parse', 'HEAD');

    const [rootA, rootB] = await Promise.all([resolveRepoRoot(repo), resolveRepoRoot(repo)]);
    expect(rootA).toBe(repo);
    expect(rootB).toBe(rootA);

    const [shaA, shaB] = await Promise.all([headSha(repo), headSha(repo)]);
    expect(shaA).toBe(expectedSha);
    expect(shaB).toBe(shaA);
  });
});

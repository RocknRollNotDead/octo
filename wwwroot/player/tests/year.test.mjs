import test from 'node:test';
import assert from 'node:assert';
import { createRequire } from 'node:module';
const { defaultPeriod, summarize } = createRequire(import.meta.url)('../year.js');

test('the default period is the latest released review', () => {
  assert.deepEqual(defaultPeriod(new Date(2026, 11, 1)), { from: '2026-01-01', to: '2026-12-01' });
  assert.deepEqual(defaultPeriod(new Date(2027, 0, 2)), { from: '2026-01-01', to: '2026-12-01' });
});

test('plays are counted by artist, song and day', () => {
  const play = (artist, title, played, seconds = 60) => ({ artist, title, played, seconds });
  const s = summarize([
    play('A', 'x', '2026-03-02T12:00:00'), play('a', 'X', '2026-03-03T12:00:00'),
    play('A', 'y', '2026-03-03T13:00:00'), play('B', 'z', '2026-03-05T12:00:00'),
  ]);
  assert.equal(s.total, 4);
  assert.equal(s.minutes, 4);
  assert.deepEqual([s.artists[0].count, s.songs[0].count, s.streak, s.activeDays], [3, 2, 2, 3]);
});

import test from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
require('../engine.js');
const { createEngine } = globalThis.OctoPlayerEngine;

const memoryStorage = () => {
  const data = new Map();
  return { getItem: k => data.get(k) ?? null, setItem: (k, v) => data.set(k, String(v)) };
};

function fakeAudio() {
  const listeners = {};
  return {
    currentTime: 0, duration: 100, paused: false, volume: 1, src: '',
    addEventListener: (n, f) => { (listeners[n] ||= []).push(f); },
    removeEventListener: () => {},
    play: () => Promise.resolve(), pause() {}, load() {},
    setAttribute() {}, removeAttribute() {}, getAttribute: () => null,
    emit(n) { (listeners[n] || []).forEach(f => f({ target: this })); },
  };
}

function client(fail) {
  const sent = [];
  return {
    sent,
    getSession: () => ({ username: 'alice' }),
    isSignedIn: () => true,
    streamUrl: id => `/rest/stream?id=${id}`,
    coverUrl: () => '',
    scrobble: (id, submission, time) => {
      if (!submission) return Promise.resolve();
      if (fail.value) return Promise.reject(fail.value);
      sent.push({ id, time });
      return Promise.resolve();
    },
  };
}

function listen(engine, audio) {
  engine.playTracks([{ id: 'ext-youtube-song-abc', title: 'T', artist: 'A', duration: 100 }]);
  for (let t = 0; t <= 60; t += 1) { audio.currentTime = t; audio.emit('timeupdate'); }
}

const settle = () => new Promise(done => setImmediate(done));

test('an outside song is kept in recent plays and across a reload', async () => {
  const storage = memoryStorage();
  const audio = fakeAudio();
  const api = client({ value: null });
  listen(createEngine({ audio, client: api, storage }), audio);
  await settle();
  assert.equal(api.sent.length, 1);
  const reloaded = createEngine({ audio: fakeAudio(), client: api, storage });
  assert.deepEqual(reloaded.getRecentPlays().map(t => t.id), ['ext-youtube-song-abc']);
});

test('a scrobble the network lost is sent once, later, with its first time', async t => {
  const storage = memoryStorage();
  const audio = fakeAudio();
  const fail = { value: new TypeError('fetch failed') };
  listen(createEngine({ audio, client: client(fail), storage }), audio);
  await settle();
  const [waiting] = JSON.parse(storage.getItem('octo.scrobbles.v1:alice'));
  assert.equal(waiting.id, 'ext-youtube-song-abc');

  t.mock.timers.enable({ apis: ['setTimeout'] });
  const api = client({ value: null });
  createEngine({ audio: fakeAudio(), client: api, storage });
  t.mock.timers.tick(5000);
  await settle();
  assert.deepEqual(api.sent, [waiting]);
  assert.deepEqual(JSON.parse(storage.getItem('octo.scrobbles.v1:alice')), []);
});

test('a refused scrobble is not sent again', async () => {
  const storage = memoryStorage();
  const audio = fakeAudio();
  listen(createEngine({ audio, client: client({ value: new Error('Server returned HTTP 403 for scrobble.') }), storage }), audio);
  await settle();
  assert.deepEqual(JSON.parse(storage.getItem('octo.scrobbles.v1:alice')), []);
});

test('a song with no length is counted after half a minute', async () => {
  const audio = fakeAudio();
  audio.duration = Infinity;
  const engine = createEngine({ audio, client: client({ value: null }), storage: memoryStorage() });
  engine.playTracks([{ id: 'ext-youtube-song-nolength', title: 'T', artist: 'A', duration: 0 }]);
  for (let t = 0; t <= 29; t += 1) { audio.currentTime = t; audio.emit('timeupdate'); }
  assert.equal(engine.getRecentPlays().length, 0);
  audio.currentTime = 30;
  audio.emit('timeupdate');
  assert.equal(engine.getRecentPlays().length, 1);
});

test('a song played on another device joins the list, each song once, newest first', async () => {
  const storage = memoryStorage();
  const audio = fakeAudio();
  const engine = createEngine({ audio, client: client({ value: null }), storage });
  listen(engine, audio);
  const list = engine.getRecentPlays([
    { id: 'zlo', played: '2999-01-01T00:00:00Z' },
    { id: 'ext-youtube-song-abc', played: '2000-01-01T00:00:00Z' },
    { id: 'never' },
  ]);
  assert.deepEqual(list.map(s => s.id), ['zlo', 'ext-youtube-song-abc']);
});

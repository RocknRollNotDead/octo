// The Add music page: a YouTube link into the music folder.
(() => {
  const el = (id) => document.getElementById(id);
  let videoId = null;

  const say = (words) => { el('am-status').textContent = words; };
  const answer = async (response) => {
    const body = await response.json().catch(() => ({}));
    if (!response.ok) throw new Error(body.error || 'Octo could not do that.');
    return body;
  };
  const run = async (button, waiting, work) => {
    button.disabled = true;
    say(waiting);
    try {
      await work();
    } catch (error) {
      say(error.noAnswer ? 'Octo is not answering.' : error.message);
    }
    button.disabled = false;
  };

  el('am-find').addEventListener('click', () => run(el('am-find'), 'Looking up…', async () => {
    el('am-details').hidden = true;
    const url = encodeURIComponent(el('am-link').value);
    const found = await answer(await api(`/api/admin/add-music/lookup?url=${url}`));
    videoId = found.videoId;
    el('am-artist').value = found.artist;
    el('am-title').value = found.title;
    el('am-details').hidden = false;
    say('Check the names, then download.');
  }));

  el('am-add').addEventListener('click', () => run(el('am-add'), 'Downloading… this can take a few minutes.', async () => {
    await answer(await api('/api/admin/add-music/link', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ videoId, artist: el('am-artist').value, title: el('am-title').value }),
    }));
    el('am-details').hidden = true;
    el('am-link').value = '';
    say('Added. It appears in the library after a short scan.');
  }));
})();

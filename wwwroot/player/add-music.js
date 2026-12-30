// Add music: a YouTube link into the library, for anyone signed in.
(function (root) {
  const doc = root.document;
  const HTML = `
    <form method="dialog" class="am-form">
      <h2>Add music</h2>
      <label>YouTube link<input type="url" name="link" placeholder="youtu.be/…" autocomplete="off"></label>
      <div class="am-details" hidden>
        <label>Artist<input type="text" name="artist"></label>
        <label>Title<input type="text" name="title"></label>
      </div>
      <p role="status"></p>
      <div class="am-actions">
        <button class="btn btn-ghost" value="close">Close</button>
        <button type="button" class="btn btn-primary" data-am-go>Find</button>
      </div>
    </form>`;

  function mount(client) {
    const dialog = doc.createElement('dialog');
    dialog.className = 'am-dialog';
    dialog.innerHTML = HTML;
    doc.body.append(dialog);
    const field = name => dialog.querySelector(`[name="${name}"]`);
    const details = dialog.querySelector('.am-details');
    const status = dialog.querySelector('[role="status"]');
    const go = dialog.querySelector('[data-am-go]');
    let videoId = null;

    const reset = () => {
      videoId = null;
      details.hidden = true;
      go.textContent = 'Find';
    };

    async function step() {
      if (go.disabled) return;
      go.disabled = true;
      try {
        if (!videoId) {
          status.textContent = 'Looking up…';
          const found = (await client.call('octoAddMusicLookup', { url: field('link').value })).addMusic;
          videoId = found.videoId;
          field('artist').value = found.artist;
          field('title').value = found.title;
          details.hidden = false;
          go.textContent = 'Download';
          status.textContent = found.title ? 'Check the names.' : 'YouTube did not name it. Type the names.';
        } else {
          status.textContent = 'Downloading… this can take a few minutes.';
          await client.post('octoAddMusicLink', { videoId, artist: field('artist').value, title: field('title').value });
          field('link').value = '';
          reset();
          status.textContent = 'Added. It shows in the library after a short scan.';
        }
      } catch (error) {
        status.textContent = error.message;
      }
      go.disabled = false;
    }

    go.addEventListener('click', step);
    field('link').addEventListener('input', reset);
    // The player's single-key shortcuts stay out of the fields, and Enter does the next step.
    dialog.addEventListener('keydown', ev => {
      ev.stopPropagation();
      if (ev.key === 'Enter' && ev.target.tagName === 'INPUT') {
        ev.preventDefault();
        step();
      }
    });
    doc.querySelectorAll('[data-add-music]').forEach(btn => btn.addEventListener('click', () => dialog.showModal()));
  }

  root.OctoAddMusic = { mount };
})(window);

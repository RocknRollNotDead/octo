// Add music: a YouTube link, files, a zip or a folder into the library, for anyone signed in.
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
      <label>Files or zip<input type="file" name="files" multiple accept="audio/*,.flac,.opus,.m4a,.ape,.wv,.dsf,.zip,.jpg,.jpeg,.png,.webp,.gif"></label>
      <label>Folder<input type="file" name="folder" webkitdirectory></label>
      <p role="status"></p>
      <div class="am-actions">
        <button class="btn btn-ghost" value="close">Close</button>
        <button type="button" class="btn btn-primary" data-am-go>Find</button>
      </div>
    </form>`;

  // What the server takes; anything else in a folder is not worth sending.
  const TAKEN = /\.(mp3|ogg|oga|opus|aac|alac|m4a|m4b|flac|wav|wma|ape|mpc|shn|aiff?|dsf|wv|wvp|tak|mka|webm|zip|jpe?g|png|webp|gif)$/i;

  const listed = (label, names) => names.length
    ? ` ${label}: ${names.length} (${names.slice(0, 5).join(', ')}${names.length > 5 ? ', …' : ''}).`
    : '';

  // One request per file, so one failure does not lose the rest.
  async function send(client, files, say) {
    const wanted = files.filter(file => TAKEN.test(file.name));
    let added = 0;
    let ignored = files.length - wanted.length;
    const skipped = [];
    const failed = [];
    for (const [index, file] of wanted.entries()) {
      say(`Uploading ${index + 1} of ${wanted.length}: ${file.name}`);
      try {
        const path = file.webkitRelativePath || file.name;
        const done = (await client.uploadFile('octoAddMusicUpload', { path }, file)).addMusic;
        added += done.added;
        ignored += done.ignored;
        skipped.push(...done.skipped);
        failed.push(...done.failed);
      } catch (error) {
        failed.push(`${file.name}: ${error.message}`);
      }
    }
    say(`Added: ${added}.${listed('Already there', skipped)}${listed('Failed', failed)}`
      + (ignored ? ` Not music: ${ignored}.` : ''));
  }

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
      pickers.forEach(el => { el.disabled = true; });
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
      pickers.forEach(el => { el.disabled = false; });
    }

    const pickers = [field('files'), field('folder')];
    pickers.forEach(picker => picker.addEventListener('change', async () => {
      const files = Array.from(picker.files || []);
      picker.value = '';
      if (!files.length) return;
      // One thing at a time: a download and an upload would share the status line.
      const busy = off => [go, ...pickers].forEach(el => { el.disabled = off; });
      busy(true);
      await send(client, files, text => { status.textContent = text; });
      busy(false);
    }));

    go.addEventListener('click', step);
    field('link').addEventListener('input', reset);
    // The player's single-key shortcuts stay out of the fields, and Enter does the next step.
    dialog.addEventListener('keydown', ev => {
      ev.stopPropagation();
      if (ev.key === 'Enter' && ev.target.tagName === 'INPUT' && ev.target.type !== 'file') {
        ev.preventDefault();
        step();
      }
    });
    doc.querySelectorAll('[data-add-music]').forEach(btn => btn.addEventListener('click', () => dialog.showModal()));
  }

  root.OctoAddMusic = { mount };
})(window);

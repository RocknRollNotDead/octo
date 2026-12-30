// "Search YouTube" under the search results; a chosen video goes to the Add music dialog.
(function (root) {
  const doc = root.document;

  const length = seconds => seconds
    ? `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`
    : '';

  function row(video) {
    const item = doc.createElement('div');
    item.className = 'yt-row';
    const text = doc.createElement('span');
    text.textContent = [video.title, video.channel, length(video.duration)].filter(Boolean).join(' · ');
    const add = doc.createElement('button');
    add.type = 'button';
    add.className = 'btn btn-ghost';
    add.textContent = 'Add';
    add.addEventListener('click', () => {
      const dialog = doc.querySelector('.am-dialog');
      const link = dialog.querySelector('[name="link"]');
      link.value = `youtu.be/${video.videoId}`;
      link.dispatchEvent(new root.Event('input'));
      dialog.showModal();
      dialog.querySelector('[data-am-go]').click();
    });
    item.append(text, add);
    return item;
  }

  function mount(client) {
    doc.addEventListener('click', async ev => {
      const button = ev.target.closest('[data-yt-search]');
      if (!button || button.disabled) return;
      const box = button.parentElement;
      button.disabled = true;
      button.textContent = 'Searching YouTube…';
      try {
        const found = (await client.call('octoYouTubeSearch', { query: button.dataset.ytSearch })).youtube.videos;
        box.replaceChildren(...found.map(row));
        if (!found.length) box.textContent = 'YouTube found nothing.';
      } catch (error) {
        button.disabled = false;
        button.textContent = `${error.message} Try again`;
      }
    });
  }

  root.OctoYouTubeSearch = { mount };
})(window);

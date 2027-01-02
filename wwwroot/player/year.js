// Year review: /player/year.html, and a December notice in the player.
(function (root) {
  'use strict';
  const pad = n => String(n).padStart(2, '0');
  const iso = d => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

  // The latest review released: this year's from 1 December, else last year's.
  function defaultPeriod(now) {
    const year = now.getMonth() === 11 ? now.getFullYear() : now.getFullYear() - 1;
    return { from: `${year}-01-01`, to: `${year}-12-01` };
  }

  function top(plays, key, extra) {
    const map = new Map();
    for (const p of plays) {
      const k = key(p);
      if (!k) continue;
      let row = map.get(k.toLowerCase());
      if (!row) map.set(k.toLowerCase(), row = { ...extra(p), cover: p.coverArt, count: 0, seconds: 0, plays: [] });
      row.count++;
      row.seconds += p.seconds || 0;
      row.plays.push(p);
    }
    return [...map.values()].sort((a, b) => b.count - a.count || b.seconds - a.seconds);
  }

  const songKey = p => `${p.artist}\u0000${p.title}`;
  const songName = p => ({ name: p.title, by: p.artist });

  function summarize(plays) {
    const sorted = [...plays].sort((a, b) => Date.parse(a.played) - Date.parse(b.played));
    const artists = top(sorted, p => p.artist, p => ({ name: p.artist }));
    for (const a of artists.slice(0, 10)) a.favorite = top(a.plays, songKey, songName)[0];
    const songs = top(sorted, songKey, songName);
    const days = top(sorted, p => iso(new Date(p.played)), p => ({ name: iso(new Date(p.played)) }));
    const months = Array(12).fill(0), hours = Array(24).fill(0);
    for (const p of sorted) {
      const d = new Date(p.played);
      months[d.getMonth()]++;
      hours[d.getHours()]++;
    }
    let streak = 0, run = 0, last = -2;
    for (const day of days.map(d => Date.parse(d.name) / 864e5).sort((a, b) => a - b)) {
      run = day === last + 1 ? run + 1 : 1;
      last = day;
      streak = Math.max(streak, run);
    }
    let repeat = null;
    for (const d of days) {
      const s = top(d.plays, songKey, songName)[0];
      if (!repeat || s.count > repeat.count) repeat = { ...s, day: d.name };
    }
    return {
      total: sorted.length,
      minutes: Math.round(sorted.reduce((s, p) => s + (p.seconds || 0), 0) / 60),
      artists, songs, streak, repeat, months, hours,
      albums: top(sorted, p => p.album && `${p.artist}\u0000${p.album}`, p => ({ name: p.album, by: p.artist })),
      genres: top(sorted, p => p.genre, p => ({ name: p.genre })),
      activeDays: days.length,
      bestDay: days[0],
      first: sorted[0],
    };
  }

  root.OctoYear = { defaultPeriod, summarize };
  if (typeof module !== 'undefined') module.exports = root.OctoYear;
  const doc = root.document;
  if (!doc) return;

  const main = doc.getElementById('year-root');
  if (!main) { // in the player
    const now = new Date(), key = `octo.year.seen.${now.getFullYear()}`;
    if (now.getMonth() !== 11 || root.localStorage.getItem(key)) return;
    const link = doc.createElement('a');
    link.href = '/player/year.html';
    link.target = '_blank';
    link.textContent = `Твои итоги ${now.getFullYear()} года готовы`;
    link.style.cssText = 'position:fixed;z-index:999;top:12px;left:50%;transform:translateX(-50%);white-space:nowrap;padding:12px 20px;border-radius:99px;background:#d9ff4f;color:#17114f;font-weight:800;text-decoration:none';
    link.addEventListener('click', () => { root.localStorage.setItem(key, '1'); link.remove(); });
    doc.body.append(link);
    return;
  }

  const client = root.OctoSubsonic.createClient({ storage: root.localStorage });
  const esc = s => String(s ?? '').replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
  const num = n => n.toLocaleString('ru-RU');
  const plural = (n, one, few, many) => {
    const a = n % 10, b = n % 100;
    return a === 1 && b !== 11 ? one : a >= 2 && a <= 4 && (b < 12 || b > 14) ? few : many;
  };
  const times = n => `${num(n)} ${plural(n, 'раз', 'раза', 'раз')}`;
  const mins = s => `${num(Math.round(s / 60))} мин`;
  const date = s => new Date(s.length === 10 ? `${s}T12:00` : s).toLocaleDateString('ru-RU', { day: 'numeric', month: 'long' });

  const list = (rows, { round = false, start = 1 } = {}) => `<ol>${rows.map((r, i) => `
    <li class="${round ? 'round' : ''}"><i>${start + i}</i>
      <img loading="lazy" alt="" src="${esc(client.coverArtUrl(r.cover, 120))}">
      <div><strong>${esc(r.name)}</strong>${r.by ? `<small>${esc(r.by)}</small>` : ''}
      <small>${times(r.count)}, ${mins(r.seconds)}${r.favorite ? `. Чаще всего: ${esc(r.favorite.name)} (${times(r.favorite.count)})` : ''}</small></div></li>`).join('')}</ol>`;
  const section = (color, title, body) => `<section class="${color}"><h2>${title}</h2>${body}</section>`;
  const bars = (values, labels) => `<div class="bars">${values.map((v, i) =>
    `<div title="${times(v)}"><span style="height:${v / Math.max(...values, 1) * 85}%"></span>${labels[i]}</div>`).join('')}</div>`;

  let shown = null;

  function render(s, period) {
    const title = period.from.slice(0, 4) === period.to.slice(0, 4) ? period.from.slice(0, 4) : 'твоей музыки';
    const range = `${date(period.from)} ${period.from.slice(0, 4)} – ${date(period.to)} ${period.to.slice(0, 4)}`;
    if (!s.total) {
      main.innerHTML = section('lime', 'За эти даты прослушиваний нет', `<p>${range}. Выбери другой период.</p>`);
      return;
    }
    const stat = (v, label) => `<div><b>${num(v)}</b>${label}</div>`;
    main.innerHTML = `
      <header><h1>Итоги<br>${title}</h1><p>${range}. История на сервере начинается с ${date(s.first.played)} в этом периоде.</p><p><button type="button" data-share="all">Поделиться</button></p></header>
      <section class="coral"><div class="big">${num(s.minutes)}</div><h2>${plural(s.minutes, 'минута', 'минуты', 'минут')} музыки</h2>
        <div class="stats">${stat(s.total, 'прослушиваний')}${stat(s.songs.length, 'разных треков')}${stat(s.artists.length, 'исполнителей')}${stat(s.activeDays, 'дней с музыкой')}${stat(s.streak, 'дней подряд, рекорд')}</div></section>
      <section class="lime"><h2>Твой исполнитель №1</h2><h1>${esc(s.artists[0].name)}</h1>
        <p>${times(s.artists[0].count)}, ${mins(s.artists[0].seconds)}, это ${Math.round(s.artists[0].count / s.total * 100)}% всех прослушиваний</p></section>
      ${section('', 'Топ-10 исполнителей', list(s.artists.slice(0, 10), { round: true }))}
      ${section('pink', 'Топ-5 треков', list(s.songs.slice(0, 5)))}
      ${section('', 'Топ-50 треков', list(s.songs.slice(0, 10)) + (s.songs.length > 10 ? `<details><summary>Показать остальные</summary>${list(s.songs.slice(10, 50), { start: 11 })}</details>` : ''))}
      ${s.albums.length ? section('coral', 'Любимые альбомы', list(s.albums.slice(0, 5))) : ''}
      ${s.genres.length ? section('lime', 'Жанры', `<ol>${s.genres.slice(0, 5).map((g, i) => `<li><i>${i + 1}</i><div><strong>${esc(g.name)}</strong><small>${times(g.count)}, ${Math.round(g.count / s.total * 100)}%</small></div></li>`).join('')}</ol>`) : ''}
      ${section('', 'Когда ты слушаешь', bars(s.months, 'янв фев мар апр май июн июл авг сен окт ноя дек'.split(' ')) + bars(s.hours, s.hours.map((_, h) => h % 3 ? '' : h)))}
      ${section('pink', 'Моменты', `<ol>
        <li><div><strong>${date(s.bestDay.name)}</strong><small>Самый музыкальный день: ${times(s.bestDay.count)}, ${mins(s.bestDay.seconds)}</small></div></li>
        <li><div><strong>${esc(s.repeat.name)}</strong><small>${esc(s.repeat.by)}. На репите ${date(s.repeat.day)}: ${times(s.repeat.count)} за день</small></div></li>
        <li><div><strong>${esc(s.first.title)}</strong><small>${esc(s.first.artist)}. С этого начался период</small></div></li></ol>`)}
      <section><h2>Поделиться</h2><div class="row">
        <button data-share="summary">Главное</button><button data-share="artists">Исполнители</button><button data-share="songs">Треки</button></div></section>`;
    shown = { s, title, range };
  }

  const image = id => new Promise(done => {
    const img = new Image();
    img.onload = () => done(img);
    img.onerror = () => done(null);
    img.src = client.coverArtUrl(id, 300);
  });

  // A 1080×1920 story card.
  async function card(kind) {
    const { s, title, range } = shown;
    const canvas = doc.createElement('canvas');
    canvas.width = 1080; canvas.height = 1920;
    const g = canvas.getContext('2d');
    const color = { summary: '#ff5d5d', artists: '#d9ff4f', songs: '#ffb6dc' }[kind];
    const rows = kind === 'songs' ? s.songs.slice(0, 5) : s.artists.slice(0, kind === 'artists' ? 10 : 3);
    const covers = await Promise.all(rows.map(r => image(r.cover)));
    const text = (str, x, y, size, weight = 900, max = 1000 - x) => {
      g.font = `${weight} ${size}px Inter, sans-serif`;
      let t = String(str);
      if (g.measureText(t).width > max) {
        while (t && g.measureText(`${t}…`).width > max) t = t.slice(0, -1);
        t += '…';
      }
      g.fillText(t, x, y);
    };
    g.fillStyle = color; g.fillRect(0, 0, 1080, 1920);
    // Record grooves in the corner.
    g.strokeStyle = 'rgba(23,17,79,.14)'; g.lineWidth = 18;
    for (let radius = 70; radius <= 430; radius += 60) {
      g.beginPath(); g.arc(1080, 0, radius, 0, Math.PI * 2); g.stroke();
    }
    g.fillStyle = '#17114f';
    g.fillRect(0, 1780, 1080, 140);
    text(`Итоги ${title}`, 80, 190, 100);
    text(range, 80, 250, 36, 600);
    let y = 340;
    if (kind === 'summary') {
      text(num(s.minutes), 80, 560, 240);
      text('минут музыки', 80, 640, 60);
      text(`${num(s.total)} прослушиваний`, 80, 760, 48);
      text(`${num(s.artists.length)} исполнителей, ${num(s.songs.length)} треков`, 80, 830, 48);
      text('Любимый трек', 80, 960, 40, 600);
      text(s.songs[0].name, 80, 1030, 64);
      text(`${s.songs[0].by}, ${times(s.songs[0].count)}`, 80, 1090, 40, 600);
      text('Топ исполнителей', 80, 1240, 56);
      y = 1290;
    }
    const h = kind === 'artists' ? 145 : kind === 'songs' ? 270 : 160;
    const side = Math.min(h - 25, 220);
    rows.forEach((r, i) => {
      const top = y + i * h, x = 150 + side + 30, mid = top + side / 2;
      text(i + 1, 70, mid + 18, 52);
      if (covers[i]) {
        g.save();
        g.beginPath();
        if (g.roundRect) g.roundRect(150, top, side, side, kind === 'songs' ? 24 : side / 2);
        else g.rect(150, top, side, side);
        g.clip();
        g.drawImage(covers[i], 150, top, side, side);
        g.restore();
      }
      text(r.name, x, mid, 44);
      text(`${r.by ? `${r.by}, ` : ''}${times(r.count)}`, x, mid + 46, 32, 600);
    });
    g.fillStyle = color;
    text('Octo', 80, 1868, 56);
    return new Promise(done => canvas.toBlob(done, 'image/png'));
  }

  // One picture, or all three: to the share sheet where there is one, else saved as files.
  async function share(kind) {
    const files = [];
    for (const k of kind === 'all' ? ['summary', 'artists', 'songs'] : [kind]) {
      files.push(new File([await card(k)], `octo-itogi-${k}.png`, { type: 'image/png' }));
    }
    if (root.navigator.canShare?.({ files })) {
      try { await root.navigator.share({ files }); return; }
      catch (e) { if (e.name === 'AbortError') return; }
    }
    for (const file of files) {
      const a = doc.createElement('a');
      a.href = URL.createObjectURL(file);
      a.download = file.name;
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 10000);
    }
  }

  const form = doc.getElementById('period');
  let asked = 0;
  async function load(period) {
    form.elements.from.value = period.from;
    form.elements.to.value = period.to;
    const mine = ++asked;
    if (!client.getSession()) {
      main.innerHTML = section('lime', 'Сначала войди', '<p><a href="/player/">Открой плеер</a>, войди и вернись на эту страницу.</p>');
      return;
    }
    main.innerHTML = section('', 'Считаю…', '');
    const end = new Date(`${period.to}T00:00`);
    end.setDate(end.getDate() + 1);
    try {
      const env = await client.call('getPlayHistory', { from: new Date(`${period.from}T00:00`).toISOString(), to: end.toISOString() });
      if (mine === asked) render(summarize(env.playHistory?.song || []), period);
    } catch (e) {
      if (mine === asked) main.innerHTML = section('coral', 'Не получилось загрузить', `<p>${esc(e.message)}</p>`);
    }
  }

  form.addEventListener('submit', e => {
    e.preventDefault();
    load({ from: form.elements.from.value, to: form.elements.to.value });
  });
  form.addEventListener('click', e => {
    const preset = e.target.dataset.preset;
    if (!preset) return;
    const now = new Date(), from = new Date(now);
    if (preset === 'year') from.setMonth(0, 1); else from.setDate(now.getDate() - 29);
    load({ from: iso(from), to: iso(now) });
  });
  main.addEventListener('click', e => { if (e.target.dataset.share) share(e.target.dataset.share); });
  load(defaultPeriod(new Date()));
})(typeof window !== 'undefined' ? window : globalThis);

import { el, fmt, artUrl, textButton, iconButton, titleBar, resizeGrip, contextMenu, slider, ask } from "./ui.js";
import { api, cmd, winOp } from "./bridge.js";
import { icon } from "./icons.js";

// Size each cover box is drawn at (CSS px), for the small copies the server makes.
const ART_PX = { "art sm": 36, "art lg": 192, "art xl": 132 };

const SECTIONS = [
  ["artists", "Artists"], ["albums", "Albums"], ["songs", "Songs"], ["playlists", "Playlists"], ["genres", "Genres"], ["decades", "Decades"],
];
const LAYOUTS = [
  ["classic", "Classic", "Winamp-style floating windows"], ["pod", "Pod", "An iPod with a click wheel"],
  ["wmp12", "Media Player 12", "Windows Media Player 12, with its own images (from SkinLab)"], ["cover", "Cover Stage", "A phone with cover flow"],
];
const SKINS = [
  ["neon", "Neon", "Dark glass and cyan glow", ["#04060b", "#00e5ff", "#ff6a00"]],
  ["hifi", "HiFi", "Brushed aluminium, green LCD", ["#bcc1c7", "#17241b", "#8dffb4"]],
  ["pod", "Pod", "White and silver, blue highlights", ["#ffffff", "#dde1e5", "#1e6fe0"]],
  ["chrome", "Chrome Deck", "Polished chrome, amber LCD", ["#a3aab2", "#1c1307", "#ffb347"]],
];

export function libraryWindow(root) {
  const nav = el("nav", { class: "lib-nav", "aria-label": "Library sections" });
  const main = el("div", { class: "lib-main" });
  const crumbs = el("div", { class: "lib-crumbs" });
  const status = el("span", { class: "lib-status" });
  let searchT = 0;
  const search = el("input", {
    class: "lib-search", type: "search", placeholder: "Search songs, artists, albums", "aria-label": "Search the library",
    oninput: (e) => { clearTimeout(searchT); searchT = setTimeout(() => b.search(e.target.value.trim()), 180); },
  });
  root.append(
    titleBar("LIBRARY"),
    el("div", { class: "body lib-body" },
      el("div", { class: "lib-toolbar" },
        el("label", { class: "lib-search-wrap" }, el("span", { class: "lib-search-icon", html: icon.search }), search),
        status,
        iconButton("refresh", "Rescan music folders", () => api("lib/scan", {}).catch(() => {}), "flat"),
      ),
      el("div", { class: "lib-split" }, nav, el("div", { class: "lib-pane lcd" }, crumbs, main)),
      el("div", { class: "lib-foot" }, el("span", { class: "spacer" }), resizeGrip()),
    ),
  );
  const b = createBrowser({ main, crumbs, onSection: (section, query) => {
    nav.replaceChildren(
      ...SECTIONS.map(([id, label]) => el("button", {
        class: `nav-item ${section === id && !query ? "on" : ""}`, onclick: () => { search.value = ""; b.go(id); },
      }, label)),
      el("div", { class: "nav-sep" }),
      el("button", { class: `nav-item ${section === "settings" ? "on" : ""}`, onclick: () => b.go("settings") }, "Settings"),
    );
  } });
  return {
    state(s) {
      status.textContent = s.scanning ? `Scanning… ${s.songs} songs` : `${s.songs} songs`;
      b.state(s);
    },
  };
}

/**
 * The library browser (artists, albums, songs, genres, decades, playlists,
 * settings) drawn into main, with a breadcrumb in crumbs. Shared by the Library
 * window and the Media Player 12 window.
 */
export function createBrowser({ main, crumbs, onSection = () => {} }) {
  let st = null;
  let section = "albums";
  let stack = []; // drill-down views: {title, load}
  let query = "";
  const renderNav = () => onSection(section, query);

  // One click opens an album, a double-click plays it. The tile is gone after the first click, and the
  // browser may not call it a double-click then: a second press soon after, in the same place, is one.
  let opened = null, swallow = 0;
  addEventListener("pointerdown", async (e) => {
    const o = opened;
    opened = null;
    if (!o || e.button !== 0 || Date.now() - o.at > 500 || Math.hypot(e.clientX - o.x, e.clientY - o.y) > 8) return;
    e.stopPropagation();
    swallow = Date.now(); // the click must not press what the album's page has in that place
    play(await api(`lib/songs?album=${encodeURIComponent(o.album.key)}`), 0, o.album.title);
  }, true);
  for (const kind of ["click", "dblclick"]) addEventListener(kind, (e) => { if (Date.now() - swallow < 600) e.stopPropagation(); }, true);

  const art = (id, cls = "art") => {
    const box = el("span", { class: cls });
    if (id) {
      const img = el("img", { src: artUrl(id, ART_PX[cls] || 192), alt: "", loading: "lazy", decoding: "async", draggable: "false" });
      img.onerror = () => img.remove();
      box.append(img);
    }
    box.insertAdjacentHTML("afterbegin", `<span class="art-ph">${icon.note}</span>`);
    return box;
  };

  function push(title, load) { stack.push({ title, load }); show(); }

  function renderCrumbs(title) {
    crumbs.replaceChildren();
    if (stack.length) {
      crumbs.append(el("button", { class: "crumb-back", onclick: () => { stack.pop(); show(); } }, "‹ Back"));
    }
    crumbs.append(el("span", { class: "crumb-title" }, title));
  }

  // show() can be asked for again while a view is still loading (a scan or a sync
  // changes the song count many times a second). Each view clears main and then
  // appends after its await, so overlapping calls used to stack one album wall on
  // top of another, all full-size covers, until the window held gigabytes. Now one
  // render runs at a time and asks made meanwhile fold into one more render.
  let rendering = null, again = false, againKeep = true;
  function show(keepScroll = false) {
    if (rendering) { again = true; againKeep = againKeep && keepScroll; return rendering; }
    rendering = (async () => {
      let keep = keepScroll;
      try {
        do {
          again = false; againKeep = true;
          try { await render(keep); } catch (e) { console.warn("library", e); }
          keep = againKeep;
        } while (again);
      } finally { rendering = null; }
    })();
    return rendering;
  }

  async function render(keepScroll) {
    const top = main.scrollTop;
    renderNav();
    main.replaceChildren();
    main.scrollTop = 0;
    if (keepScroll) requestAnimationFrame(() => { main.scrollTop = top; });
    if (query) { renderCrumbs(`Search: “${query}”`); return songsView(await api(`lib/songs?q=${encodeURIComponent(query)}`), `Search: ${query}`); }
    if (stack.length) { const top = stack[stack.length - 1]; renderCrumbs(top.title); return top.load(); }
    const title = { artists: "Artists", albums: "Albums", songs: "All songs", playlists: "Playlists", genres: "Genres", decades: "Decades", settings: "Settings" }[section];
    renderCrumbs(title);
    if (section === "artists") return artistsView();
    if (section === "albums") return albumsView(await api("lib/albums"));
    if (section === "songs") return songsView(await api("lib/songs"), "All songs");
    if (section === "playlists") return playlistsView();
    if (section === "genres") return genresView();
    if (section === "decades") return decadesView();
    if (section === "settings") return settingsView();
  }

  async function artistsView() {
    const rows = await api("lib/artists");
    if (!rows.length) return empty();
    main.append(el("div", { class: "rows" }, rows.map((a) => el("button", {
      class: "row-btn", onclick: () => push(a.name, async () => artistView(a.name)),
    }, art(a.artId, "art sm"), el("span", { class: "rb-main" }, el("span", { class: "rb-title" }, a.name),
      el("span", { class: "rb-sub" }, `${a.albums} album${a.albums === 1 ? "" : "s"} · ${a.songs} songs`))))));
  }

  async function artistView(name) {
    const [albums, songs] = await Promise.all([api(`lib/albums?artist=${encodeURIComponent(name)}`), api(`lib/songs?artist=${encodeURIComponent(name)}`)]);
    albumsView(albums);
    main.append(el("h3", { class: "lib-h" }, "Songs"));
    songsView(songs, name, false);
  }

  function albumsView(albums) {
    if (!albums.length) return empty();
    main.append(el("div", { class: "grid" }, albums.map((a) => el("button", {
      class: "tile", title: `${a.title} — ${a.artist}`,
      onclick: (e) => { opened = { album: a, at: Date.now(), x: e.clientX, y: e.clientY }; push(a.title, async () => albumView(a)); },
    }, art(a.artId, "art lg"), el("span", { class: "tile-title" }, a.title),
      el("span", { class: "tile-sub" }, [a.artist, a.year || null].filter(Boolean).join(" · "))))));
  }

  async function albumView(a) {
    const songs = await api(`lib/songs?album=${encodeURIComponent(a.key)}`);
    const total = songs.reduce((s, t) => s + t.durationMs, 0);
    main.append(el("div", { class: "album-head" }, art(a.artId, "art xl"),
      el("div", { class: "album-meta" },
        el("div", { class: "album-title" }, a.title),
        el("div", { class: "album-sub" }, [a.artist, a.year || null, `${songs.length} songs`, fmt(total)].filter(Boolean).join(" · ")),
        actions(songs, a.title))));
    songsView(songs, a.title, false, true);
  }

  async function playlistsView() {
    const rows = await api("playlists");
    main.append(el("div", { class: "lib-actions" },
      textButton("NEW PLAYLIST", "Make an empty playlist", async () => { const n = await ask("Name of the new playlist", { input: true, ok: "CREATE" }); if (n) { await api("playlists", { name: n, ids: [] }); show(); } }, "accent"),
      textButton("SAVE QUEUE", "Save what's in the playlist window as a playlist", async () => {
        const n = await ask("Save the current queue as", { input: true, ok: "SAVE" }); if (n && st?.queue?.length) { await api("playlists", { name: n, ids: st.queue.map((q) => q.id) }); show(); }
      })));
    if (!rows.length) return empty("No playlists yet. Save the queue, or right-click songs and choose Add to playlist.");
    main.append(el("div", { class: "rows" }, rows.map((p) => {
      const r = el("button", { class: "row-btn", onclick: () => push(p.name, async () => playlistView(p.id)) },
        art(p.artId, "art sm"), el("span", { class: "rb-main" }, el("span", { class: "rb-title" }, p.name),
          el("span", { class: "rb-sub" }, `${p.songs} songs · ${fmt(p.durationMs)}`)));
      r.addEventListener("contextmenu", (e) => contextMenu(e.clientX, e.clientY, [
        { label: "Rename…", run: async () => { const n = await ask("Rename the playlist", { input: true, value: p.name, ok: "RENAME" }); if (n) { await api(`playlists/${p.id}/rename`, { name: n }); show(); } } },
        { label: "Delete playlist", run: async () => { if (await ask(`Delete the playlist “${p.name}”? The songs stay in your library.`, { ok: "DELETE", danger: true })) { await api(`playlists/${p.id}/delete`, {}); show(); } } },
      ]));
      return r;
    })));
  }

  async function playlistView(id) {
    const { playlist, tracks } = await api(`playlists/${id}`);
    main.append(el("div", { class: "album-meta pl-meta" }, el("div", { class: "album-title" }, playlist.name),
      el("div", { class: "album-sub" }, `${tracks.length} songs · ${fmt(tracks.reduce((s, t) => s + t.durationMs, 0))}`)));
    songsView(tracks, playlist.name, true, false, id);
  }

  async function genresView() {
    const rows = await api("lib/genres");
    if (!rows.length) return empty("No genres yet. Songs without a genre tag don't appear here.");
    main.append(el("div", { class: "rows" }, rows.map((g) => el("button", {
      class: "row-btn", onclick: () => push(g.name, async () => songsView(await api(`lib/songs?genre=${encodeURIComponent(g.name)}`), g.name)),
    }, el("span", { class: "rb-main" }, el("span", { class: "rb-title" }, g.name), el("span", { class: "rb-sub" }, `${g.songs} songs`))))));
  }

  async function decadesView() {
    const rows = await api("lib/decades");
    if (!rows.length) return empty("No years in the tags yet.");
    main.append(el("div", { class: "rows" }, rows.map((d) => el("button", {
      class: "row-btn", onclick: () => push(`${d}s`, async () => songsView(await api(`lib/songs?decade=${d}`), `${d}s`)),
    }, el("span", { class: "rb-main" }, el("span", { class: "rb-title" }, `${d}s`))))));
  }

  function actions(songs, source) {
    const ids = songs.map((t) => t.id);
    return el("div", { class: "lib-actions" },
      textButton("PLAY", "Play these songs", () => play(songs, 0, source), "accent"),
      textButton("PLAY NEXT", "Play right after the current song", () => cmd("enqueue", { ids, next: true })),
      textButton("ADD TO END", "Add after everything already lined up", () => cmd("enqueue", { ids, next: false })),
      textButton("+ PLAYLIST", "Add these songs to a playlist", (e) => { const r = e.currentTarget.getBoundingClientRect(); addToPlaylist(ids, r.left, r.bottom + 2); }),
    );
  }

  function play(songs, i, source) { cmd("playTracks", { ids: songs.map((t) => t.id), i, source }); }

  async function addToPlaylist(ids, x, y) {
    const lists = await api("playlists");
    contextMenu(x, y, [
      { label: "New playlist…", run: async () => { const n = await ask("Name of the new playlist", { input: true, ok: "CREATE" }); if (n) await api("playlists", { name: n, ids }); } },
      ...(lists.length ? ["-"] : []),
      ...lists.map((p) => ({ label: p.name, run: async () => { const r = await api(`playlists/${p.id}/add`, { ids }); toast(r.added ? `Added to ${p.name}${r.already ? ` · ${r.already} already there` : ""}` : `Already in ${p.name}`); } })),
    ]);
  }

  function songsView(songs, source, withActions = true, albumMode = false, playlistId = null) {
    if (!songs.length) return empty(query ? "Nothing matches that search." : undefined);
    if (withActions) main.append(actions(songs, source));
    const playingId = st?.track?.id;
    main.append(el("div", { class: "songs", role: "list" }, songs.map((t, i) => {
      const r = el("div", { class: `song ${t.id === playingId ? "cur" : ""}`, role: "listitem", tabindex: "0", title: t.path, "data-id": t.id },
        el("span", { class: "s-n" }, albumMode && t.trackNo ? String(t.trackNo) : String(i + 1)),
        el("span", { class: "s-t" }, el("span", { class: "s-title" }, t.title),
          albumMode ? null : el("span", { class: "s-sub" }, `${t.artist} · ${t.album}`)),
        el("span", { class: "s-codec" }, t.codec + (t.bitDepth ? ` ${t.bitDepth}` : "")),
        el("span", { class: "s-dur" }, fmt(t.durationMs)));
      r.addEventListener("dblclick", () => play(songs, i, source));
      r.addEventListener("keydown", (e) => { if (e.key === "Enter") play(songs, i, source); });
      r.addEventListener("contextmenu", (e) => contextMenu(e.clientX, e.clientY, [
        { label: "Play from here", run: () => play(songs, i, source) },
        { label: "Play next", run: () => cmd("enqueue", { ids: [t.id], next: true }) },
        { label: "Add to end of queue", run: () => cmd("enqueue", { ids: [t.id], next: false }) },
        "-",
        { label: "Add to playlist…", run: () => addToPlaylist([t.id], e.clientX, e.clientY) },
        { label: "Lyrics…  (find, save into the file)", run: async () => { await winOp("open", { name: "lyrics" }); api("lyrics/show", { id: t.id }).catch(() => {}); } },
        ...(playlistId ? [{ label: "Remove from this playlist", run: async () => { await api(`playlists/${playlistId}/remove`, { i }); show(); } }] : []),
      ]));
      return r;
    })));
  }

  function empty(msg) {
    const none = !st || st.songs === 0;
    main.append(el("div", { class: "lib-empty" },
      el("div", { class: "lib-empty-title" }, none ? (st?.scanning ? "Scanning your music…" : "No music yet") : "Nothing here"),
      el("div", {}, msg || (none ? "Add the folders where your FLAC and MP3 files live in Settings." : "")),
      none && !st?.scanning ? textButton("OPEN SETTINGS", "Add music folders", () => { section = "settings"; stack = []; show(); }, "accent") : null));
  }

  async function settingsView() {
    const folders = (await api("lib/folders").catch(() => [])) || [];
    const list = el("div", { class: "folders" }, folders.length ? folders.map((f) => el("div", { class: "folder" },
      el("span", { class: "folder-ic", html: icon.folder }), el("span", { class: "folder-path" }, f),
      iconButton("close", `Stop watching ${f}`, async () => { await api("lib/folders", { folders: folders.filter((x) => x !== f) }); show(); }, "flat small"))) :
      el("div", { class: "muted" }, "No folders yet."));
    const pathInput = el("input", { class: "path-input", placeholder: "C:\\Users\\you\\Music", "aria-label": "Folder path" });
    const manual = el("div", { class: "manual", hidden: true }, pathInput,
      textButton("ADD", "Add this folder", async () => { if (pathInput.value.trim()) { await api("lib/folders", { folders: [...folders, pathInput.value.trim()] }); show(); } }));
    const add = textButton("ADD FOLDER…", "Choose a folder with music", async () => {
      try { await api("lib/folders", { pick: true }); show(); } catch { manual.hidden = false; pathInput.focus(); }
    }, "accent");
    const xf = slider({ label: "Crossfade", cls: "xf", onChange: (v) => cmd("crossfade", { ms: Math.round(v * 12) * 1000 }) });
    xf.set((st?.crossfadeMs || 0) / 12000);
    const xfLabel = el("span", { class: "xf-label" }, st?.crossfadeMs ? `${st.crossfadeMs / 1000} s` : "Off (gapless)");
    xf.addEventListener("pointerup", () => setTimeout(show, 150));
    const about = await api("about").catch(() => ({ version: "" }));
    const desk = await api("look").catch(() => ({ desktop: "" }));

    main.append(...[
      el("section", { class: "set" }, el("h3", { class: "lib-h" }, "Music folders"),
        el("p", { class: "muted" }, "Kororythm watches these folders and adds new FLAC and MP3 files on its own."),
        list, el("div", { class: "set-row" }, add, textButton("RESCAN", "Read every folder again", () => api("lib/scan", {}))), manual),
      phoneSection(),
      desk.desktop ? el("section", { class: "set" }, el("h3", { class: "lib-h" }, "Desktop"),
        el("label", { class: "set-row check" },
          el("input", { type: "checkbox", checked: desk.follow, onchange: (e) => api("look", { follow: e.target.checked }) }),
          "Follow the desktop's look"),
        el("p", { class: "muted" }, `The desktop wears ${desk.desktop}. The layout and skin you pick here are remembered for it, and change when KoroUITalgias changes the desktop.`)) : null,
      el("section", { class: "set" }, el("h3", { class: "lib-h" }, "Layout"),
        el("div", { class: "skins" }, LAYOUTS.map(([id, name, blurb]) => el("button", {
          class: `skin-card ${st?.layout === id ? "on" : ""}`, "aria-pressed": String(st?.layout === id),
          onclick: () => cmd("layout", { name: id }),
        }, el("span", { class: "layout-ic", html: icon[`l_${id}`] || "" }), el("span", { class: "skin-name" }, name), el("span", { class: "skin-blurb" }, blurb))))),
      el("section", { class: "set" }, el("h3", { class: "lib-h" }, "Skin"),
        el("div", { class: "skins" }, SKINS.map(([id, name, blurb, sw]) => el("button", {
          class: `skin-card ${st?.skin === id ? "on" : ""}`, "aria-pressed": String(st?.skin === id),
          onclick: () => cmd("skin", { name: id }),
        }, el("span", { class: "swatches" }, sw.map((c) => el("span", { class: "sw", style: `background:${c}` }))),
          el("span", { class: "skin-name" }, name), el("span", { class: "skin-blurb" }, blurb))))),
      el("section", { class: "set" }, el("h3", { class: "lib-h" }, "Playback"),
        el("div", { class: "set-row" }, el("span", { class: "set-label" }, "Crossfade"), xf, xfLabel),
        el("label", { class: "set-row check" },
          el("input", { type: "checkbox", checked: !!st?.alwaysOnTop, onchange: (e) => cmd("alwaysTop", { on: e.target.checked }) }),
          "Keep Kororythm's windows above other windows")),
      el("section", { class: "set" }, el("h3", { class: "lib-h" }, "About"),
        el("p", { class: "muted" }, `Kororythm for ${about.os === "linux" ? "Linux" : "Windows"} ${about.version} · GPL-3.0`),
        el("div", { class: "set-row" }, textButton("HELP & WHAT'S NEW", "Where everything is (F1)", () => winOp("open", { name: "help" }), "accent"))),
    ].filter(Boolean));
  }

  // Phone: pair and sync from Settings too (the Sync window does the work and the animation).
  function phoneSection() {
    const box = el("section", { class: "set" }, el("h3", { class: "lib-h" }, "Phone"),
      el("p", { class: "muted" }, "Pair your Android phone to sync songs, playlists and play counts, or to use it as a remote for this PC."));
    const list = el("div", { class: "folders" });
    const row = el("div", { class: "set-row" },
      textButton("PAIR A PHONE", "Show a pairing code in the Sync window", async () => { await winOp("open", { name: "sync" }); api("sync/code", {}).catch(() => {}); }, "accent"),
      textButton("OPEN SYNC", "Open the Sync window", () => winOp("open", { name: "sync" })));
    box.append(list, row);
    api("sync").then((s) => {
      list.replaceChildren(...(s.devices?.length ? s.devices.map((d) => el("div", { class: "folder" },
        el("span", { class: "folder-ic", html: icon.phone || icon.folder }), el("span", { class: "folder-path" }, `${d.name}${d.lastSync ? " · synced " + new Date(d.lastSync).toLocaleString() : " · not synced yet"}`)))
        : [el("div", { class: "muted" }, "No phone paired yet.")]));
    }).catch(() => list.replaceChildren(el("div", { class: "muted" }, "Sync is not available.")));
    return box;
  }

  function toast(msg) {
    const t = el("div", { class: "toast", role: "status" }, msg);
    document.body.append(t);
    setTimeout(() => t.remove(), 2200);
  }

  let lastSongs = -1, dirty = false, settle = 0;
  // New songs redraw the view once the scan or sync has been quiet for a moment,
  // and not at all while the window is hidden (it redraws when it shows again).
  function songsChanged() {
    clearTimeout(settle);
    settle = setTimeout(() => {
      if (st?.scanning) return songsChanged();
      if (document.hidden) { dirty = true; return; }
      lastSongs = st.songs; show(true);
    }, 1500);
  }
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden && dirty) { dirty = false; lastSongs = st?.songs; show(true); }
  });
  return {
    go(sec) { section = sec; stack = []; query = ""; show(); },
    search(q) { query = q; show(); },
    state(s) {
      const first = !st;
      const prev = st;
      st = s;
      if (first || (section === "settings" && (prev?.skin !== s.skin || prev?.layout !== s.layout))) { lastSongs = s.songs; show(); }
      else if (s.songs !== lastSongs) songsChanged();
      const playingId = s.track?.id;
      main.querySelectorAll(".song").forEach((r) => r.classList.toggle("cur", r.dataset.id === playingId));
    },
  };
}

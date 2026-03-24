import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import type { Track, SpectrumTag, SpectrumFilter, TrackFilters, ScanResult, Stats, UpdateTrackData } from './types';

interface IdentifyResult {
  total: number;
  matched: number;
  noMatch: number;
  errors: number;
}

// ─── State ───────────────────────────────────────────────────────────────────

interface AppState {
  tracks: Track[];
  selectedTrackId: number | null;
  selectedBinaryTags: string[];
  selectedSpectrumTags: SpectrumTag[];
  searchText: string;
  binaryTagFilters: Set<string>;
  spectrumFilters: SpectrumFilter[];
  allBinaryTags: string[];
  allSpectrumTags: string[];
}

const state: AppState = {
  tracks: [],
  selectedTrackId: null,
  selectedBinaryTags: [],
  selectedSpectrumTags: [],
  searchText: '',
  binaryTagFilters: new Set(),
  spectrumFilters: [],
  allBinaryTags: [],
  allSpectrumTags: [],
};

let searchTimer: ReturnType<typeof setTimeout> | null = null;
const appWindow = getCurrentWindow();

// ─── Boot ─────────────────────────────────────────────────────────────────────

document.addEventListener('DOMContentLoaded', async () => {
  setupWindowControls();
  setupEventListeners();
  setupIdentify();
  await Promise.all([refreshStats(), refreshTracks(), refreshTagLists(), refreshLastFolder()]);
});

// ─── Window controls ──────────────────────────────────────────────────────────

function setupWindowControls(): void {
  el('btn-minimize').addEventListener('click', () => appWindow.minimize());
  el('btn-maximize').addEventListener('click', () => appWindow.toggleMaximize());
  el('btn-close').addEventListener('click',    () => appWindow.close());

  el('titlebar').addEventListener('mousedown', (e) => {
    if ((e.target as HTMLElement).closest('#window-controls')) return;
    appWindow.startDragging();
  });
}

// ─── Last folder ──────────────────────────────────────────────────────────────

async function refreshLastFolder(): Promise<void> {
  const folder = await invoke<string | null>('get_last_folder');
  setLastFolderUI(folder);
}

function setLastFolderUI(folder: string | null): void {
  const label  = el('last-folder');
  const rescan = el('btn-rescan') as HTMLButtonElement;
  if (folder) {
    label.textContent = folder.length > 32 ? '…' + folder.slice(-32) : folder;
    label.title = folder;
    rescan.classList.remove('hidden');
    rescan.dataset.folder = folder;
  } else {
    label.textContent = '';
    rescan.classList.add('hidden');
  }
}

// ─── Stats ────────────────────────────────────────────────────────────────────

async function refreshStats(): Promise<void> {
  const s = await invoke<Stats>('get_stats');
  el('stats').innerHTML =
    `<strong>${s.total}</strong> tracks &bull; ` +
    `<strong>${s.binaryTags}</strong> binary &bull; ` +
    `<strong>${s.spectrumTags}</strong> spectrum`;
}

// ─── Tracks ───────────────────────────────────────────────────────────────────

async function refreshTracks(): Promise<void> {
  const filters: TrackFilters = {};
  if (state.searchText)             filters.search          = state.searchText;
  if (state.binaryTagFilters.size)  filters.binaryTags      = [...state.binaryTagFilters];
  if (state.spectrumFilters.length) filters.spectrumFilters = state.spectrumFilters;

  const hasFilters = Object.keys(filters).length > 0;
  state.tracks = await invoke<Track[]>('get_tracks', { filters: hasFilters ? filters : null });
  renderTrackTable();
}

function renderTrackTable(): void {
  const tbody = el('track-tbody');
  const empty = el('empty-state') as HTMLElement;

  if (!state.tracks.length) {
    tbody.innerHTML = '';
    empty.style.display = 'flex';
    return;
  }
  empty.style.display = 'none';

  tbody.innerHTML = state.tracks.map(t => `
    <tr class="track-row${t.id === state.selectedTrackId ? ' selected' : ''}" data-id="${t.id}">
      <td>${esc(t.title  ?? '—')}</td>
      <td>${esc(t.artist ?? '—')}</td>
      <td class="mono">${fmtDuration(t.duration)}</td>
      <td><div class="chip-list" id="btags-${t.id}"></div></td>
      <td><div class="chip-list" id="stags-${t.id}"></div></td>
    </tr>`).join('');

  tbody.querySelectorAll<HTMLTableRowElement>('.track-row').forEach(row => {
    row.addEventListener('click', () => selectTrack(Number(row.dataset.id)));
  });

  state.tracks.forEach(t => loadTagCells(t.id));
}

async function loadTagCells(trackId: number): Promise<void> {
  const [bTags, sTags] = await Promise.all([
    invoke<string[]>('get_track_binary_tags', { trackId }),
    invoke<SpectrumTag[]>('get_track_spectrum_tags', { trackId }),
  ]);
  const bCell = document.getElementById(`btags-${trackId}`);
  const sCell = document.getElementById(`stags-${trackId}`);
  if (bCell) bCell.innerHTML = bTags.map(t => `<span class="chip chip-b">${esc(t)}</span>`).join('');
  if (sCell) sCell.innerHTML = sTags.map(t => `<span class="chip chip-s">${esc(t.name)}:${t.score}</span>`).join('');
}

// ─── Sidebar tag lists ────────────────────────────────────────────────────────

async function refreshTagLists(): Promise<void> {
  const [bTags, sTags] = await Promise.all([
    invoke<string[]>('get_binary_tags'),
    invoke<string[]>('get_spectrum_tags'),
  ]);
  state.allBinaryTags   = bTags;
  state.allSpectrumTags = sTags;
  renderBinaryFilters();
}

function renderBinaryFilters(): void {
  const container = el('binary-tag-filters');
  if (!state.allBinaryTags.length) {
    container.innerHTML = '<em class="muted">No tags yet</em>';
    return;
  }
  container.innerHTML = state.allBinaryTags.map(tag => `
    <label class="tag-check">
      <input type="checkbox" data-tag="${esc(tag)}" ${state.binaryTagFilters.has(tag) ? 'checked' : ''}>
      ${esc(tag)}
    </label>`).join('');

  container.querySelectorAll<HTMLInputElement>('input[type=checkbox]').forEach(cb => {
    cb.addEventListener('change', () => {
      cb.checked
        ? state.binaryTagFilters.add(cb.dataset.tag!)
        : state.binaryTagFilters.delete(cb.dataset.tag!);
      refreshTracks();
    });
  });
}

function renderSpectrumFilterList(): void {
  const list = el('spectrum-filters-list');
  list.innerHTML = state.spectrumFilters.map((f, i) => `
    <div class="sf-pill">
      <span>${esc(f.name)} ${f.min ?? 1}–${f.max ?? 10}</span>
      <button class="remove-sf" data-i="${i}">✕</button>
    </div>`).join('');

  list.querySelectorAll<HTMLButtonElement>('.remove-sf').forEach(btn => {
    btn.addEventListener('click', () => {
      state.spectrumFilters.splice(Number(btn.dataset.i), 1);
      renderSpectrumFilterList();
      refreshTracks();
    });
  });
}

// ─── Track selection & detail panel ──────────────────────────────────────────

async function selectTrack(trackId: number): Promise<void> {
  state.selectedTrackId = trackId;

  document.querySelectorAll<HTMLTableRowElement>('.track-row').forEach(r => {
    r.classList.toggle('selected', Number(r.dataset.id) === trackId);
  });

  const track = state.tracks.find(t => t.id === trackId);
  if (!track) return;

  const [bTags, sTags] = await Promise.all([
    invoke<string[]>('get_track_binary_tags', { trackId }),
    invoke<SpectrumTag[]>('get_track_spectrum_tags', { trackId }),
  ]);
  state.selectedBinaryTags   = bTags;
  state.selectedSpectrumTags = sTags;

  renderDetail(track);
  el('detail-panel').classList.remove('hidden');
}

function renderDetail(track: Track): void {
  (el('detail-title')  as HTMLInputElement).value = track.title  ?? '';
  (el('detail-artist') as HTMLInputElement).value = track.artist ?? '';
  el('detail-filepath').textContent = track.filepath;
  renderDetailBinaryTags();
  renderDetailSpectrumTags();
}

function renderDetailBinaryTags(): void {
  const container = el('detail-binary-tags');
  container.innerHTML = state.selectedBinaryTags.map(tag => `
    <span class="chip chip-b removable">
      ${esc(tag)}<button class="chip-rm" data-tag="${esc(tag)}">✕</button>
    </span>`).join('');

  container.querySelectorAll<HTMLButtonElement>('.chip-rm').forEach(btn => {
    btn.addEventListener('click', async () => {
      await invoke('remove_binary_tag', { trackId: state.selectedTrackId!, name: btn.dataset.tag! });
      state.selectedBinaryTags = state.selectedBinaryTags.filter(t => t !== btn.dataset.tag);
      renderDetailBinaryTags();
      loadTagCells(state.selectedTrackId!);
      await Promise.all([refreshTagLists(), refreshStats()]);
    });
  });
}

function renderDetailSpectrumTags(): void {
  const container = el('detail-spectrum-tags');
  container.innerHTML = state.selectedSpectrumTags.map(tag => `
    <div class="stag-row">
      <span class="chip chip-s">${esc(tag.name)}</span>
      <input type="number" class="score-input" min="1" max="10"
             value="${tag.score}" data-name="${esc(tag.name)}">
      <button class="remove-stag" data-name="${esc(tag.name)}">✕</button>
    </div>`).join('');

  container.querySelectorAll<HTMLInputElement>('.score-input').forEach(inp => {
    inp.addEventListener('change', async () => {
      const score = parseInt(inp.value);
      if (isNaN(score) || score < 1 || score > 10) return;
      await invoke('set_spectrum_tag', { trackId: state.selectedTrackId!, name: inp.dataset.name!, score });
      const tag = state.selectedSpectrumTags.find(t => t.name === inp.dataset.name);
      if (tag) tag.score = score;
      loadTagCells(state.selectedTrackId!);
    });
  });

  container.querySelectorAll<HTMLButtonElement>('.remove-stag').forEach(btn => {
    btn.addEventListener('click', async () => {
      await invoke('remove_spectrum_tag', { trackId: state.selectedTrackId!, name: btn.dataset.name! });
      state.selectedSpectrumTags = state.selectedSpectrumTags.filter(t => t.name !== btn.dataset.name);
      renderDetailSpectrumTags();
      loadTagCells(state.selectedTrackId!);
      await Promise.all([refreshTagLists(), refreshStats()]);
    });
  });
}

// ─── Identify library ─────────────────────────────────────────────────────────

function setupIdentify(): void {
  const btn    = el('btn-identify') as HTMLButtonElement;
  const status = el('identify-status');
  const wrap   = el('identify-progress-wrap');
  const bar    = el('identify-progress-bar');

  btn.classList.remove('hidden');

  listen<IdentifyResult>('identify-complete', async ({ payload: r }) => {
    btn.disabled = false;
    bar.style.width = '100%';
    status.textContent = `Done — ${r.matched} matched, ${r.noMatch} no match, ${r.errors} errors`;
    await Promise.all([refreshTracks(), refreshStats()]);
  });

  btn.addEventListener('click', async () => {
    try {
      const total = await invoke<number>('identify_library');
      if (total === 0) {
        status.textContent = 'All tracks already identified.';
        return;
      }
      btn.disabled = true;
      wrap.classList.remove('hidden');
      bar.style.width = '0%';
      status.textContent = `Identifying ${total} tracks in background…`;
    } catch (e) {
      status.textContent = `Error: ${e}`;
    }
  });
}

// ─── Event listeners ──────────────────────────────────────────────────────────

function setupEventListeners(): void {

  async function runScan(folder: string): Promise<void> {
    const statusEl = el('scan-status');
    (el('btn-scan')   as HTMLButtonElement).disabled = true;
    (el('btn-rescan') as HTMLButtonElement).disabled = true;
    statusEl.textContent = 'Scanning…';
    try {
      const result = await invoke<ScanResult>('scan_folder', { folderPath: folder });
      const errNote = result.errors.length ? `, ${result.errors.length} error(s)` : '';
      statusEl.textContent = `Added ${result.added}, skipped ${result.skipped}${errNote}`;
      await invoke('set_last_folder', { folder });
      setLastFolderUI(folder);
      await Promise.all([refreshStats(), refreshTracks(), refreshTagLists()]);
      // Identification kicks off automatically in background if API key is set
      if (result.added > 0) {
        el('identify-status').textContent = `Identifying ${result.added} new track(s) in background…`;
        el('identify-progress-wrap').classList.remove('hidden');
        (el('btn-identify') as HTMLButtonElement).disabled = true;
      }
    } finally {
      (el('btn-scan')   as HTMLButtonElement).disabled = false;
      (el('btn-rescan') as HTMLButtonElement).disabled = false;
    }
  }

  el('btn-scan').addEventListener('click', async () => {
    const folder = await open({ directory: true, multiple: false }) as string | null;
    if (!folder) return;
    await runScan(folder);
  });

  el('btn-rescan').addEventListener('click', async () => {
    const folder = (el('btn-rescan') as HTMLButtonElement).dataset.folder;
    if (!folder) return;
    await runScan(folder);
  });

  el('search-input').addEventListener('input', (e) => {
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => {
      state.searchText = (e.target as HTMLInputElement).value.trim();
      refreshTracks();
    }, 200);
  });

  el('btn-add-sf').addEventListener('click', () => {
    const name = (el('sf-name') as HTMLInputElement).value.trim().toLowerCase();
    if (!name) return;
    const min = parseInt((el('sf-min') as HTMLInputElement).value) || 1;
    const max = parseInt((el('sf-max') as HTMLInputElement).value) || 10;

    const idx = state.spectrumFilters.findIndex(f => f.name === name);
    if (idx >= 0) state.spectrumFilters[idx] = { name, min, max };
    else state.spectrumFilters.push({ name, min, max });

    (el('sf-name') as HTMLInputElement).value = '';
    renderSpectrumFilterList();
    refreshTracks();
  });

  el('sf-name').addEventListener('keydown', (e) => {
    if ((e as KeyboardEvent).key === 'Enter') (el('btn-add-sf') as HTMLButtonElement).click();
  });

  function saveDetails(): void {
    if (!state.selectedTrackId) return;
    const title  = (el('detail-title')  as HTMLInputElement).value.trim() || null;
    const artist = (el('detail-artist') as HTMLInputElement).value.trim() || null;
    const data: UpdateTrackData = { id: state.selectedTrackId, title, artist };
    invoke('update_track', { data }).then(() => {
      const track = state.tracks.find(t => t.id === state.selectedTrackId);
      if (track) { track.title = title; track.artist = artist; }
      const row = document.querySelector<HTMLTableRowElement>(
        `.track-row[data-id="${state.selectedTrackId}"]`
      );
      if (row) {
        row.cells[0].textContent = title  ?? '—';
        row.cells[1].textContent = artist ?? '—';
      }
    });
  }

  ['detail-title', 'detail-artist'].forEach(id => {
    const inp = el(id) as HTMLInputElement;
    inp.addEventListener('blur', saveDetails);
    inp.addEventListener('keydown', (e) => { if ((e as KeyboardEvent).key === 'Enter') inp.blur(); });
  });

  el('btn-add-binary-tag').addEventListener('click', async () => {
    const inp  = el('new-binary-tag') as HTMLInputElement;
    const name = inp.value.trim();
    if (!name || !state.selectedTrackId) return;
    await invoke('add_binary_tag', { trackId: state.selectedTrackId, name });
    inp.value = '';
    state.selectedBinaryTags = await invoke<string[]>('get_track_binary_tags', { trackId: state.selectedTrackId });
    renderDetailBinaryTags();
    loadTagCells(state.selectedTrackId);
    await Promise.all([refreshTagLists(), refreshStats()]);
  });

  el('new-binary-tag').addEventListener('keydown', (e) => {
    if ((e as KeyboardEvent).key === 'Enter') (el('btn-add-binary-tag') as HTMLButtonElement).click();
  });

  el('btn-set-spectrum-tag').addEventListener('click', async () => {
    const nameInp  = el('new-spectrum-tag')   as HTMLInputElement;
    const scoreInp = el('new-spectrum-score') as HTMLInputElement;
    const name  = nameInp.value.trim();
    const score = parseInt(scoreInp.value);
    if (!name || !state.selectedTrackId || isNaN(score) || score < 1 || score > 10) return;
    await invoke('set_spectrum_tag', { trackId: state.selectedTrackId, name, score });
    nameInp.value  = '';
    scoreInp.value = '5';
    state.selectedSpectrumTags = await invoke<SpectrumTag[]>('get_track_spectrum_tags', { trackId: state.selectedTrackId });
    renderDetailSpectrumTags();
    loadTagCells(state.selectedTrackId);
    await Promise.all([refreshTagLists(), refreshStats()]);
  });

  el('new-spectrum-tag').addEventListener('keydown', (e) => {
    if ((e as KeyboardEvent).key === 'Enter') (el('btn-set-spectrum-tag') as HTMLButtonElement).click();
  });

  el('btn-delete-track').addEventListener('click', async () => {
    if (!state.selectedTrackId) return;
    if (!confirm('Remove this track from the library?\n(The file on disk is not affected.)')) return;
    await invoke('delete_track', { id: state.selectedTrackId });
    state.selectedTrackId = null;
    el('detail-panel').classList.add('hidden');
    await Promise.all([refreshStats(), refreshTracks(), refreshTagLists()]);
  });
}

// ─── Helpers ──────────────────────────────────────────────────────────────────

function el(id: string): HTMLElement {
  const elem = document.getElementById(id);
  if (!elem) throw new Error(`Element #${id} not found`);
  return elem;
}

function fmtDuration(sec: number | null): string {
  if (!sec) return '—';
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60).toString().padStart(2, '0');
  return `${m}:${s}`;
}

function esc(str: string | null | undefined): string {
  return String(str ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

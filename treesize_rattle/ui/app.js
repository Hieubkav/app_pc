(function () {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const {
    formatBytes,
    escapeHtml,
    initTreemap,
    updateTreemap,
    redrawTreemap,
    renderDonut,
    renderExtBars,
  } = window.DiskCharts;

  const state = {
    view: 'drives',
    prevViewBeforeSearch: 'explorer',
    drives: [],
    summary: null,
    currentNodeId: 0,
    currentParentId: null,
    sortBy: 'size',
    largestFilter: 'all',
    cleanupFilter: 'all',
    selectedDevJunk: new Set(),
    dupReport: null,
    selectedDuplicates: new Set(),
    isScanning: false,
  };

  const $ = (id) => document.getElementById(id);

  function fmtNum(n) {
    return Number(n || 0).toLocaleString('vi-VN');
  }

  function fmtElapsed(ms) {
    if (ms < 1000) return `${ms} ms`;
    return `${(ms / 1000).toFixed(2)}s`;
  }

  function fmtDate(unix) {
    if (!unix || unix <= 0) return '-';
    const d = new Date(unix * 1000);
    return d.toLocaleDateString('vi-VN');
  }

  let toastTimer = null;
  function showToast(msg) {
    const el = $('toast');
    el.textContent = msg;
    el.classList.remove('hidden');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.add('hidden'), 3200);
  }

  function showConfirm(title, desc) {
    return new Promise((resolve) => {
      const modal = $('confirm-modal');
      $('modal-title').textContent = title;
      $('modal-desc').textContent = desc;
      modal.classList.remove('hidden');

      const cleanup = (result) => {
        modal.classList.add('hidden');
        $('modal-cancel').onclick = null;
        $('modal-confirm').onclick = null;
        resolve(result);
      };

      $('modal-cancel').onclick = () => cleanup(false);
      $('modal-confirm').onclick = () => cleanup(true);
    });
  }

  function setView(viewName) {
    state.view = viewName;
    document.querySelectorAll('.view').forEach((v) => {
      const active = v.id === `view-${viewName}`;
      v.classList.toggle('hidden', !active);
      v.classList.toggle('active', active);
    });
    document.querySelectorAll('.nav-item').forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.view === viewName);
    });
    if (viewName === 'explorer') {
      requestAnimationFrame(() => redrawTreemap());
    }
  }

  function setDataViewsEnabled(enabled) {
    ['explorer', 'charts', 'largest', 'devjunk', 'duplicates'].forEach((v) => {
      const btn = document.querySelector(`.nav-item[data-view="${v}"]`);
      if (btn) btn.disabled = !enabled;
    });
    $('global-search').disabled = !enabled;
    $('btn-rescan').classList.toggle('hidden', !enabled);
    $('btn-export').classList.toggle('hidden', !enabled);
  }

  // Drives
  async function loadDrives() {
    try {
      const drives = await invoke('get_drives');
      state.drives = drives;
      renderDrives(drives);
    } catch (err) {
      showToast(`Không tải được danh sách ổ đĩa: ${err}`);
    }
  }

  function renderDrives(drives) {
    const grid = $('drives-grid');
    const side = $('sidebar-drives');

    if (!drives.length) {
      grid.innerHTML = '<div class="empty-state">Không tìm thấy ổ đĩa nào.</div>';
      side.innerHTML = '';
      return;
    }

    grid.innerHTML = drives
      .map((d) => {
        const barColor =
          d.usedPercent > 88 ? '#EA4335' : d.usedPercent > 72 ? '#FBBC04' : '#1A73E8';
        return `
          <div class="drive-card" data-path="${escapeHtml(d.path)}">
            <div class="drive-card-head">
              <div class="drive-badge-row">
                <div class="drive-icon-box">${escapeHtml(d.letter)}</div>
                <div>
                  <div class="drive-title">${escapeHtml(d.label)}</div>
                  <div class="drive-sub">${escapeHtml(d.driveType)} · ${escapeHtml(d.path)}</div>
                </div>
              </div>
              <span class="drive-fs-chip">${escapeHtml(d.fsType || 'DISK')}</span>
            </div>
            <div class="drive-meter">
              <div class="drive-meter-fill" style="width:${d.usedPercent.toFixed(1)}%;background:${barColor}"></div>
            </div>
            <div class="drive-stats">
              <span>Đã dùng <strong>${formatBytes(d.usedBytes)}</strong> / ${formatBytes(d.totalBytes)}</span>
              <span>Trống ${formatBytes(d.freeBytes)}</span>
            </div>
          </div>
        `;
      })
      .join('');

    grid.querySelectorAll('.drive-card').forEach((card) => {
      card.addEventListener('click', () => startScan(card.dataset.path));
    });

    side.innerHTML = drives
      .map((d) => {
        const barColor =
          d.usedPercent > 88 ? '#EA4335' : d.usedPercent > 72 ? '#FBBC04' : '#1A73E8';
        return `
          <button class="mini-drive" data-path="${escapeHtml(d.path)}" title="Quét ổ ${escapeHtml(d.path)}">
            <div class="mini-drive-top">
              <strong>${escapeHtml(d.letter)} ${escapeHtml(d.label)}</strong>
              <span>${d.usedPercent.toFixed(0)}%</span>
            </div>
            <div class="mini-bar-track">
              <div class="mini-bar-fill" style="width:${d.usedPercent.toFixed(1)}%;background:${barColor}"></div>
            </div>
          </button>
        `;
      })
      .join('');

    side.querySelectorAll('.mini-drive').forEach((btn) => {
      btn.addEventListener('click', () => startScan(btn.dataset.path));
    });
  }

  // Scanning
  async function startScan(path) {
    if (!path) return;
    state.isScanning = true;
    state.dupReport = null;
    state.selectedDevJunk.clear();
    state.selectedDuplicates.clear();

    $('scan-banner').classList.remove('hidden');
    $('scan-status-title').textContent = `Đang quét ${path}`;
    $('scan-status-metrics').textContent = 'Đang khởi chạy đa luồng...';
    $('scan-current-path').textContent = path;

    try {
      const summary = await invoke('start_scan', { path });
      state.summary = summary;
      state.currentNodeId = summary.rootId;
      state.isScanning = false;
      $('scan-banner').classList.add('hidden');

      setDataViewsEnabled(true);
      applySummary(summary);
      await openNode(summary.rootId);
      setView('explorer');

      const statusMsg = summary.cancelled
        ? `Đã dừng quét sau ${fmtElapsed(summary.elapsedMs)} (${fmtNum(summary.totalFiles)} tệp)`
        : `Quét xong ${fmtNum(summary.totalFiles)} tệp trong ${fmtElapsed(summary.elapsedMs)} (${fmtNum(summary.filesPerSec)} tệp/s)`;
      showToast(statusMsg);
    } catch (err) {
      state.isScanning = false;
      $('scan-banner').classList.add('hidden');
      showToast(`Lỗi quét: ${err}`);
    }
  }

  function applySummary(s) {
    $('sum-total-size').textContent = formatBytes(s.totalSize);
    $('sum-root-path').textContent = s.rootPath;
    $('sum-root-path').title = s.rootPath;
    $('sum-files').textContent = fmtNum(s.totalFiles);
    $('sum-dirs').textContent = fmtNum(s.totalDirs);
    $('sum-elapsed').textContent = fmtElapsed(s.elapsedMs);
    $('sum-speed').textContent = `${fmtNum(s.filesPerSec)} tệp/s`;

    $('speed-pill').classList.remove('hidden');
    $('speed-pill-text').textContent = `${fmtElapsed(s.elapsedMs)} · ${fmtNum(s.filesPerSec)} tệp/s`;

    // Segmented Storage Bar
    const bar = $('storage-bar');
    const legend = $('storage-legend');
    bar.innerHTML = s.categories
      .filter((c) => c.percent >= 0.4)
      .map(
        (c) =>
          `<div class="seg-slice" style="width:${c.percent.toFixed(2)}%;background:${c.color}" title="${escapeHtml(c.label)}: ${formatBytes(c.bytes)} (${c.percent.toFixed(1)}%)"></div>`
      )
      .join('');

    legend.innerHTML = s.categories
      .map(
        (c) => `
        <span class="legend-item">
          <span class="legend-dot" style="background:${c.color}"></span>
          <span>${escapeHtml(c.label)}</span>
          <strong>${formatBytes(c.bytes)}</strong>
        </span>
      `
      )
      .join('');

    // Charts View
    renderDonut($('donut-chart'), $('donut-legend'), s.categories, s.totalSize);
    renderExtBars($('ext-bars'), s.topExtensions);

    // Largest Files View
    renderLargestFilters(s.categories);
    renderLargestList();

    // Cleanup Advisor Banner inside Explorer + Sidebar Badge
    const badge = $('badge-devjunk');
    const hintBar = $('cleanup-hint-bar');
    if (s.safeSuggestionCount > 0) {
      badge.textContent = formatBytes(s.safeReclaimableBytes);
      badge.classList.remove('hidden');
      $('cleanup-hint-text').innerHTML = `Đề xuất dọn dẹp: Có thể giải phóng an toàn <strong>${formatBytes(s.safeReclaimableBytes)}</strong> từ <strong>${s.safeSuggestionCount} thư mục</strong> (tái tạo được, xóa vào Thùng rác).`;
      hintBar.classList.remove('hidden');
    } else if (s.cleanupSuggestions.length > 0) {
      badge.textContent = `${s.cleanupSuggestions.length}`;
      badge.classList.remove('hidden');
      hintBar.classList.add('hidden');
    } else {
      badge.classList.add('hidden');
      hintBar.classList.add('hidden');
    }
    renderCleanupFilters();
    renderCleanupList();

    // Reset duplicate view placeholder
    $('dup-summary-bar').classList.add('hidden');
    $('dup-list').innerHTML = `
      <div class="empty-state">
        <p>Bấm <strong>Quét trùng lặp ngay</strong> để chạy bộ đối chiếu BLAKE3 đa luồng trên <strong>${escapeHtml(s.rootPath)}</strong>.</p>
      </div>
    `;
  }

  // Explorer Node Navigation
  async function openNode(nodeId) {
    try {
      const [res, treemap] = await Promise.all([
        invoke('get_node_children', {
          nodeId,
          sortBy: state.sortBy,
          sortDesc: state.sortBy !== 'name',
          limit: 500,
        }),
        invoke('get_treemap_data', { nodeId, maxDepth: 2 }),
      ]);

      state.currentNodeId = nodeId;
      state.currentParentId = res.node.parentId;

      renderBreadcrumbs(res.breadcrumbs);
      renderTreeList(res.children, res.truncated, res.totalChildren);

      $('btn-treemap-up').classList.toggle('hidden', res.node.parentId === null);
      $('treemap-subtitle').textContent = `${res.node.name} · ${formatBytes(res.node.size)}`;
      updateTreemap(treemap);
    } catch (err) {
      showToast(`Không mở được thư mục: ${err}`);
    }
  }

  function renderBreadcrumbs(crumbs) {
    const el = $('breadcrumbs');
    el.innerHTML = crumbs
      .map((c, idx) => {
        const isLast = idx === crumbs.length - 1;
        return `
          ${idx > 0 ? '<span class="crumb-sep">›</span>' : ''}
          <button class="crumb ${isLast ? 'current' : ''}" data-id="${c.id}">${escapeHtml(c.name)}</button>
        `;
      })
      .join('');

    el.querySelectorAll('.crumb').forEach((btn) => {
      btn.addEventListener('click', () => openNode(Number(btn.dataset.id)));
    });
    el.scrollLeft = el.scrollWidth;
  }

  function folderSvg(color) {
    return `<svg viewBox="0 0 24 24" width="16" height="16" fill="${color}" stroke="none"><path d="M10 4H4a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-8l-2-2z"/></svg>`;
  }

  function fileSvg(color) {
    return `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="${color}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z"/><polyline points="14 2 14 8 20 8"/></svg>`;
  }

  const ICON_EXPLORER = `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/><polyline points="15 3 21 3 21 9"/><line x1="10" y1="14" x2="21" y2="3"/></svg>`;
  const ICON_TRASH = `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/></svg>`;

  function renderTreeList(items, truncated, total) {
    const el = $('tree-list');
    if (!items.length) {
      el.innerHTML = '<div class="empty-state">Thư mục trống.</div>';
      return;
    }

    const html = items
      .map((it) => {
        const iconBg = it.isDir ? 'var(--blue-soft)' : `${it.color}20`;
        const iconColor = it.isDir ? 'var(--blue)' : it.color;
        const pct = Math.min(Math.max(it.percentOfParent, 0), 100);
        const adviceBadge = it.advice
          ? `<span class="advice-pill ${it.advice.level}" title="${escapeHtml(it.advice.reason)} — ${escapeHtml(it.advice.restoreHint)}">${escapeHtml(it.advice.badge)}</span>`
          : '';
        const adviceNote = it.advice
          ? `${it.advice.reason} ${it.advice.restoreHint}`
          : '';
        return `
          <div class="tree-row" data-id="${it.id}" data-dir="${it.isDir}" data-path="${escapeHtml(it.path)}" data-name="${escapeHtml(it.name)}" data-size="${it.size}" data-advice="${escapeHtml(adviceNote)}">
            <div class="row-name-cell">
              <span class="row-icon" style="background:${iconBg}">${it.isDir ? folderSvg(iconColor) : fileSvg(iconColor)}</span>
              <div class="row-text">
                <div class="row-title-line">
                  <span class="row-title" title="${escapeHtml(it.name)}">${escapeHtml(it.name)}</span>
                  ${adviceBadge}
                </div>
              </div>
            </div>
            <div class="pct-cell">
              <div class="pct-track">
                <div class="pct-fill" style="width:${pct.toFixed(1)}%;background:${it.color}"></div>
              </div>
              <span class="pct-num">${pct.toFixed(1)}%</span>
            </div>
            <div class="size-cell">${formatBytes(it.size)}</div>
            <div class="files-cell">${it.isDir ? fmtNum(it.fileCount) : '-'}</div>
            <div class="row-actions">
              <button class="row-act-btn act-open" title="Mở trong Windows Explorer">${ICON_EXPLORER}</button>
              <button class="row-act-btn danger act-delete" title="Xóa vào Thùng rác">${ICON_TRASH}</button>
            </div>
          </div>
        `;
      })
      .join('');

    const footer = truncated
      ? `<div style="padding:10px 14px;font-size:12px;color:var(--text-muted);text-align:center">Hiển thị top ${items.length} / ${fmtNum(total)} mục lớn nhất để giữ độ mượt tối đa.</div>`
      : '';

    el.innerHTML = html + footer;

    el.querySelectorAll('.tree-row').forEach((row) => {
      const id = Number(row.dataset.id);
      const isDir = row.dataset.dir === 'true';
      const path = row.dataset.path;
      const name = row.dataset.name;
      const size = Number(row.dataset.size);

      row.addEventListener('click', (e) => {
        if (e.target.closest('.row-act-btn')) return;
        if (isDir) openNode(id);
      });

      row.querySelector('.act-open').addEventListener('click', (e) => {
        e.stopPropagation();
        openExplorer(path);
      });

      row.querySelector('.act-delete').addEventListener('click', (e) => {
        e.stopPropagation();
        const extra = row.dataset.advice ? `\n\nGợi ý: ${row.dataset.advice}` : '';
        confirmAndTrash([id], `${isDir ? 'thư mục' : 'tệp'} "${name}" (${formatBytes(size)})${extra}`);
      });
    });
  }

  // Largest Files
  function renderLargestFilters(categories) {
    const wrap = $('largest-filters');
    const pills = [
      { id: 'all', label: 'Tất cả' },
      ...categories.map((c) => ({ id: c.id, label: c.label })),
    ];
    wrap.innerHTML = pills
      .map(
        (p) =>
          `<button class="filter-pill ${state.largestFilter === p.id ? 'active' : ''}" data-cat="${p.id}">${escapeHtml(p.label)}</button>`
      )
      .join('');
    wrap.querySelectorAll('.filter-pill').forEach((btn) => {
      btn.addEventListener('click', () => {
        state.largestFilter = btn.dataset.cat;
        renderLargestFilters(state.summary.categories);
        renderLargestList();
      });
    });
  }

  function renderLargestList() {
    if (!state.summary) return;
    const list = $('largest-list');
    const items = state.summary.largestFiles.filter(
      (f) => state.largestFilter === 'all' || f.category === state.largestFilter
    );

    if (!items.length) {
      list.innerHTML = '<div class="empty-state">Không có tệp nào thuộc nhóm này.</div>';
      return;
    }

    list.innerHTML = items
      .map(
        (it) => `
        <div class="tree-row largest-row" data-id="${it.id}" data-path="${escapeHtml(it.path)}" data-name="${escapeHtml(it.name)}" data-size="${it.size}">
          <div class="row-name-cell">
            <span class="row-icon" style="background:${it.color}20">${fileSvg(it.color)}</span>
            <div class="row-text">
              <span class="row-title">${escapeHtml(it.name)}</span>
              <span class="row-subpath" title="${escapeHtml(it.path)}">${escapeHtml(it.path)}</span>
            </div>
          </div>
          <div><span class="cat-chip"><span class="legend-dot" style="background:${it.color}"></span>${escapeHtml(it.category)}</span></div>
          <div class="size-cell">${formatBytes(it.size)}</div>
          <div class="row-actions">
            <button class="row-act-btn act-open" title="Mở trong Explorer">${ICON_EXPLORER}</button>
            <button class="row-act-btn danger act-delete" title="Xóa vào Thùng rác">${ICON_TRASH}</button>
          </div>
        </div>
      `
      )
      .join('');

    bindListRowActions(list);
  }

  // Smart Folder Cleanup Advisor
  function renderCleanupFilters() {
    if (!state.summary) return;
    const all = state.summary.cleanupSuggestions || [];
    const safeCount = all.filter((s) => s.advice.level === 'safe').length;
    const reviewCount = all.filter((s) => s.advice.level === 'review').length;
    const devCount = all.filter((s) => s.advice.category === 'dev').length;
    const cacheCount = all.filter((s) => s.advice.category === 'cache').length;
    const emptyCount = all.filter((s) => s.advice.category === 'empty').length;

    const pills = [
      { id: 'all', label: `Tất cả (${all.length})` },
      { id: 'safe', label: `An toàn xóa (${safeCount})` },
      { id: 'review', label: `Nên kiểm tra (${reviewCount})` },
      { id: 'dev', label: `Rác Dev (${devCount})` },
      { id: 'cache', label: `Cache & Temp (${cacheCount})` },
      { id: 'empty', label: `Thư mục rỗng (${emptyCount})` },
    ];

    const wrap = $('cleanup-filters');
    wrap.innerHTML = pills
      .map(
        (p) =>
          `<button class="filter-pill ${state.cleanupFilter === p.id ? 'active' : ''}" data-filter="${p.id}">${escapeHtml(p.label)}</button>`
      )
      .join('');

    wrap.querySelectorAll('.filter-pill').forEach((btn) => {
      btn.addEventListener('click', () => {
        state.cleanupFilter = btn.dataset.filter;
        renderCleanupFilters();
        renderCleanupList();
      });
    });
  }

  function renderCleanupList() {
    if (!state.summary) return;
    const all = state.summary.cleanupSuggestions || [];
    const s = state.summary;

    $('devjunk-subtitle').textContent = all.length
      ? `Đề xuất ${all.length} thư mục · Có thể giải phóng an toàn ngay ${formatBytes(s.safeReclaimableBytes)} từ ${s.safeSuggestionCount} thư mục tái tạo được.`
      : 'Sạch sẽ! Không phát hiện thư mục rác, cache thừa hay thư mục lớn bất thường.';

    const items = all.filter((it) => {
      switch (state.cleanupFilter) {
        case 'safe':
          return it.advice.level === 'safe';
        case 'review':
          return it.advice.level === 'review';
        case 'dev':
          return it.advice.category === 'dev';
        case 'cache':
          return it.advice.category === 'cache';
        case 'empty':
          return it.advice.category === 'empty';
        default:
          return true;
      }
    });

    const list = $('devjunk-list');
    if (!items.length) {
      list.innerHTML = '<div class="empty-state">Không có thư mục đề xuất nào thuộc bộ lọc này.</div>';
      updateDevJunkDeleteBtn();
      return;
    }

    list.innerHTML = items
      .map(
        (it) => `
        <div class="tree-row devjunk-row" data-id="${it.id}" data-dir="true" data-path="${escapeHtml(it.path)}" data-name="${escapeHtml(it.parentName)}/${escapeHtml(it.name)}" data-size="${it.size}">
          <div><input type="checkbox" class="devjunk-chk" data-id="${it.id}" ${state.selectedDevJunk.has(it.id) ? 'checked' : ''} /></div>
          <div class="row-name-cell">
            <div class="row-text">
              <div class="row-title-line">
                <span class="row-title">${escapeHtml(it.name)}</span>
                <span class="muted-sm">trong ${escapeHtml(it.parentName)}</span>
              </div>
              <span class="advice-reason" title="${escapeHtml(it.advice.reason)} — ${escapeHtml(it.advice.restoreHint)}">${escapeHtml(it.advice.reason)}</span>
              <span class="row-subpath" title="${escapeHtml(it.path)}">${escapeHtml(it.path)}</span>
            </div>
          </div>
          <div><span class="advice-pill ${it.advice.level}" title="${escapeHtml(it.advice.restoreHint)}">${escapeHtml(it.advice.badge)}</span></div>
          <div class="size-cell">${formatBytes(it.size)}</div>
          <div class="row-actions">
            <button class="row-act-btn act-open" title="Mở trong Explorer">${ICON_EXPLORER}</button>
            <button class="row-act-btn danger act-delete" title="Xóa vào Thùng rác">${ICON_TRASH}</button>
          </div>
        </div>
      `
      )
      .join('');

    list.querySelectorAll('.devjunk-chk').forEach((chk) => {
      chk.addEventListener('change', () => {
        const id = Number(chk.dataset.id);
        if (chk.checked) state.selectedDevJunk.add(id);
        else state.selectedDevJunk.delete(id);
        updateDevJunkDeleteBtn();
      });
    });

    bindListRowActions(list, true);
    updateDevJunkDeleteBtn();
  }

  function updateDevJunkDeleteBtn() {
    const btn = $('btn-devjunk-delete');
    const count = state.selectedDevJunk.size;
    if (!count || !state.summary) {
      btn.disabled = true;
      btn.textContent = 'Xóa mục đã chọn vào Thùng rác';
      return;
    }
    const bytes = (state.summary.cleanupSuggestions || [])
      .filter((d) => state.selectedDevJunk.has(d.id))
      .reduce((acc, d) => acc + d.size, 0);
    btn.disabled = false;
    btn.textContent = `Xóa ${count} thư mục (${formatBytes(bytes)})`;
  }

  // Duplicate Finder
  async function runDuplicateFinder() {
    const btn = $('btn-run-dup');
    const minSizeMb = Number($('dup-min-size').value || 1);
    btn.disabled = true;
    btn.textContent = 'Đang băm BLAKE3...';

    try {
      const report = await invoke('find_duplicates', { minSizeMb });
      state.dupReport = report;
      state.selectedDuplicates.clear();
      renderDuplicates(report);
      showToast(`Tìm xong trong ${fmtElapsed(report.elapsedMs)} — phát hiện ${report.totalGroups} nhóm trùng lặp`);
    } catch (err) {
      showToast(`Lỗi tìm trùng lặp: ${err}`);
    } finally {
      btn.disabled = false;
      btn.textContent = 'Quét trùng lặp ngay';
    }
  }

  function renderDuplicates(report) {
    const bar = $('dup-summary-bar');
    const list = $('dup-list');

    if (!report.groups.length) {
      bar.classList.add('hidden');
      list.innerHTML = `<div class="empty-state">Tuyệt vời! Không tìm thấy tệp trùng lặp nào (đã kiểm tra ${fmtNum(report.filesHashed)} tệp ứng viên trong ${fmtElapsed(report.elapsedMs)}).</div>`;
      return;
    }

    bar.classList.remove('hidden');
    $('dup-summary-text').innerHTML = `Tìm thấy <strong>${fmtNum(report.totalGroups)} nhóm</strong> (${fmtNum(report.totalDuplicateFiles)} tệp) · Lãng phí <strong style="color:var(--red)">${formatBytes(report.totalWastedBytes)}</strong> · Băm ${fmtNum(report.filesHashed)} tệp trong ${fmtElapsed(report.elapsedMs)}`;

    list.innerHTML = report.groups
      .map(
        (g) => `
        <div class="dup-group">
          <div class="dup-group-head">
            <span><strong>${formatBytes(g.fileSize)}</strong> × ${g.files.length} bản sao · Dư thừa <strong style="color:var(--red)">${formatBytes(g.wastedBytes)}</strong></span>
            <span class="muted-sm">BLAKE3: ${escapeHtml(g.hash)}</span>
          </div>
          ${g.files
            .map(
              (f) => `
            <div class="dup-file-row">
              <input type="checkbox" class="dup-chk" data-id="${f.id}" data-size="${g.fileSize}" ${state.selectedDuplicates.has(f.id) ? 'checked' : ''} />
              <div class="row-text">
                <span class="row-title">${escapeHtml(f.name)}</span>
                <span class="row-subpath" title="${escapeHtml(f.path)}">${escapeHtml(f.path)}</span>
              </div>
              <span class="muted-sm" style="text-align:right">${fmtDate(f.modifiedUnix)}</span>
              <div class="row-actions" style="opacity:1">
                <button class="row-act-btn dup-open" data-path="${escapeHtml(f.path)}" title="Mở trong Explorer">${ICON_EXPLORER}</button>
              </div>
            </div>
          `
            )
            .join('')}
        </div>
      `
      )
      .join('');

    list.querySelectorAll('.dup-chk').forEach((chk) => {
      chk.addEventListener('change', () => {
        const id = Number(chk.dataset.id);
        if (chk.checked) state.selectedDuplicates.add(id);
        else state.selectedDuplicates.delete(id);
        updateDupDeleteBtn();
      });
    });

    list.querySelectorAll('.dup-open').forEach((btn) => {
      btn.addEventListener('click', () => openExplorer(btn.dataset.path));
    });
    updateDupDeleteBtn();
  }

  function updateDupDeleteBtn() {
    const btn = $('btn-dup-delete');
    const count = state.selectedDuplicates.size;
    if (!count || !state.dupReport) {
      btn.disabled = true;
      btn.textContent = 'Xóa bản thừa vào Thùng rác';
      return;
    }
    let bytes = 0;
    for (const g of state.dupReport.groups) {
      for (const f of g.files) {
        if (state.selectedDuplicates.has(f.id)) bytes += g.fileSize;
      }
    }
    btn.disabled = false;
    btn.textContent = `Xóa ${count} bản thừa (${formatBytes(bytes)})`;
  }

  // Search
  let searchTimer = null;
  async function performSearch(query) {
    const q = query.trim();
    $('search-clear').classList.toggle('hidden', !q);
    if (!q) {
      if (state.view === 'search') setView(state.prevViewBeforeSearch || 'explorer');
      return;
    }
    if (state.view !== 'search') {
      state.prevViewBeforeSearch = state.view;
    }
    try {
      const results = await invoke('search_nodes', { query: q, limit: 150 });
      $('search-heading').textContent = `Kết quả cho "${q}" (${results.length})`;
      const list = $('search-list');
      if (!results.length) {
        list.innerHTML = '<div class="empty-state">Không tìm thấy mục nào khớp từ khóa.</div>';
      } else {
        list.innerHTML = results
          .map(
            (it) => `
            <div class="tree-row largest-row" data-id="${it.id}" data-dir="${it.isDir}" data-path="${escapeHtml(it.path)}" data-name="${escapeHtml(it.name)}" data-size="${it.size}">
              <div class="row-name-cell">
                <span class="row-icon" style="background:${it.isDir ? 'var(--blue-soft)' : it.color + '20'}">${it.isDir ? folderSvg('var(--blue)') : fileSvg(it.color)}</span>
                <div class="row-text">
                  <span class="row-title">${escapeHtml(it.name)}</span>
                  <span class="row-subpath" title="${escapeHtml(it.path)}">${escapeHtml(it.path)}</span>
                </div>
              </div>
              <div><span class="cat-chip">${it.isDir ? 'Thư mục' : escapeHtml(it.category)}</span></div>
              <div class="size-cell">${formatBytes(it.size)}</div>
              <div class="row-actions">
                <button class="row-act-btn act-open" title="Mở trong Explorer">${ICON_EXPLORER}</button>
                <button class="row-act-btn danger act-delete" title="Xóa vào Thùng rác">${ICON_TRASH}</button>
              </div>
            </div>
          `
          )
          .join('');
        bindListRowActions(list, true);
      }
      setView('search');
    } catch (err) {
      showToast(`Lỗi tìm kiếm: ${err}`);
    }
  }

  function bindListRowActions(container, allowDirClick = false) {
    container.querySelectorAll('.tree-row').forEach((row) => {
      const id = Number(row.dataset.id);
      const path = row.dataset.path;
      const name = row.dataset.name;
      const size = Number(row.dataset.size);
      const isDir = row.dataset.dir === 'true';

      if (allowDirClick && isDir) {
        row.style.cursor = 'pointer';
        row.addEventListener('click', (e) => {
          if (e.target.closest('.row-act-btn, input, label')) return;
          openNode(id);
          setView('explorer');
        });
      }

      row.querySelector('.act-open')?.addEventListener('click', (e) => {
        e.stopPropagation();
        openExplorer(path);
      });

      row.querySelector('.act-delete')?.addEventListener('click', (e) => {
        e.stopPropagation();
        confirmAndTrash([id], `"${name}" (${formatBytes(size)})`);
      });
    });
  }

  // Actions
  async function openExplorer(path) {
    try {
      await invoke('open_in_explorer', { path });
    } catch (err) {
      showToast(`${err}`);
    }
  }

  async function confirmAndTrash(nodeIds, label) {
    if (!nodeIds.length) return;
    const ok = await showConfirm(
      'Chuyển vào Thùng rác Windows?',
      `Bạn chuẩn bị đưa ${label} vào Thùng rác. Bạn vẫn có thể khôi phục lại từ Recycle Bin nếu cần.`
    );
    if (!ok) return;

    try {
      const res = await invoke('delete_to_trash', { nodeIds });
      for (const id of res.deletedIds) {
        state.selectedDevJunk.delete(id);
        state.selectedDuplicates.delete(id);
      }
      const freshSummary = await invoke('get_summary');
      state.summary = freshSummary;
      applySummary(freshSummary);
      await openNode(state.currentNodeId);
      if (state.view === 'search' && $('global-search').value.trim()) {
        await performSearch($('global-search').value);
      }
      if (res.failed.length) {
        showToast(`Đã xóa ${res.deletedIds.length} mục (${formatBytes(res.freedBytes)}), ${res.failed.length} mục lỗi.`);
      } else {
        showToast(`Đã đưa ${res.deletedIds.length} mục vào Thùng rác · Giải phóng ${formatBytes(res.freedBytes)}`);
      }
    } catch (err) {
      showToast(`Lỗi xóa: ${err}`);
    }
  }

  // Theme
  function initTheme() {
    const saved = localStorage.getItem('diskpulse-theme') || 'light';
    applyTheme(saved);
  }

  function applyTheme(theme) {
    document.documentElement.setAttribute('data-theme', theme);
    localStorage.setItem('diskpulse-theme', theme);
    $('icon-moon').classList.toggle('hidden', theme === 'dark');
    $('icon-sun').classList.toggle('hidden', theme !== 'dark');
    redrawTreemap();
  }

  // Wire up events
  function initEvents() {
    $('btn-home').addEventListener('click', () => setView('drives'));
    $('btn-refresh-drives').addEventListener('click', loadDrives);

    $('btn-pick-folder').addEventListener('click', async () => {
      const folder = await invoke('pick_folder_dialog');
      if (folder) startScan(folder);
    });

    $('btn-cancel-scan').addEventListener('click', () => invoke('cancel_scan'));

    $('btn-rescan').addEventListener('click', () => {
      if (state.summary) startScan(state.summary.rootPath);
    });

    $('btn-export').addEventListener('click', async () => {
      try {
        const saved = await invoke('export_csv_report', { nodeId: state.currentNodeId });
        if (saved) showToast(`Đã xuất báo cáo CSV: ${saved}`);
      } catch (err) {
        showToast(`Lỗi xuất CSV: ${err}`);
      }
    });

    $('btn-theme').addEventListener('click', () => {
      const cur = document.documentElement.getAttribute('data-theme');
      applyTheme(cur === 'dark' ? 'light' : 'dark');
    });

    document.querySelectorAll('.nav-item').forEach((btn) => {
      btn.addEventListener('click', () => {
        if (!btn.disabled) setView(btn.dataset.view);
      });
    });

    $('sort-select').addEventListener('change', (e) => {
      state.sortBy = e.target.value;
      if (state.summary) openNode(state.currentNodeId);
    });

    $('btn-treemap-up').addEventListener('click', () => {
      if (state.currentParentId !== null) openNode(state.currentParentId);
    });

    $('global-search').addEventListener('input', (e) => {
      clearTimeout(searchTimer);
      searchTimer = setTimeout(() => performSearch(e.target.value), 180);
    });

    $('search-clear').addEventListener('click', () => {
      $('global-search').value = '';
      performSearch('');
    });

    $('btn-close-search').addEventListener('click', () => {
      $('global-search').value = '';
      $('search-clear').classList.add('hidden');
      setView(state.prevViewBeforeSearch || 'explorer');
    });

    $('btn-open-cleanup').addEventListener('click', () => setView('devjunk'));

    $('btn-devjunk-select-safe').addEventListener('click', () => {
      if (!state.summary) return;
      const safeItems = (state.summary.cleanupSuggestions || []).filter(
        (d) => d.advice.level === 'safe'
      );
      const allSelected =
        safeItems.length > 0 && safeItems.every((d) => state.selectedDevJunk.has(d.id));
      if (allSelected) {
        safeItems.forEach((d) => state.selectedDevJunk.delete(d.id));
      } else {
        safeItems.forEach((d) => state.selectedDevJunk.add(d.id));
      }
      renderCleanupList();
    });

    $('btn-devjunk-delete').addEventListener('click', () => {
      const ids = Array.from(state.selectedDevJunk);
      confirmAndTrash(ids, `${ids.length} thư mục đề xuất đã chọn`);
    });

    $('btn-run-dup').addEventListener('click', runDuplicateFinder);

    $('btn-dup-smart-select').addEventListener('click', () => {
      if (!state.dupReport) return;
      state.selectedDuplicates.clear();
      for (const g of state.dupReport.groups) {
        const sorted = [...g.files].sort((a, b) => b.modifiedUnix - a.modifiedUnix);
        // Keep newest (index 0), select older duplicates
        for (let i = 1; i < sorted.length; i++) {
          state.selectedDuplicates.add(sorted[i].id);
        }
      }
      renderDuplicates(state.dupReport);
    });

    $('btn-dup-delete').addEventListener('click', () => {
      const ids = Array.from(state.selectedDuplicates);
      confirmAndTrash(ids, `${ids.length} tệp trùng lặp đã chọn`);
    });

    // Global keyboard shortcut: Ctrl+K to focus search
    window.addEventListener('keydown', (e) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        const inp = $('global-search');
        if (!inp.disabled) {
          e.preventDefault();
          inp.focus();
          inp.select();
        }
      }
    });

    listen('scan-progress', (event) => {
      const p = event.payload;
      $('scan-status-metrics').textContent = `${fmtNum(p.filesScanned)} tệp · ${formatBytes(p.bytesScanned)} · ${fmtNum(p.filesPerSec)} tệp/s · ${fmtElapsed(p.elapsedMs)}`;
      $('scan-current-path').textContent = p.currentPath;
    });
  }

  initTheme();
  initTreemap($('treemap-canvas'), $('treemap-tooltip'), (id) => openNode(id));
  initEvents();
  loadDrives();
})();

// Google-style interactive charts: Squarified Treemap (HiDPI Canvas) + Donut SVG + Bar charts

window.DiskCharts = (function () {
  function formatBytes(bytes) {
    if (!bytes || bytes <= 0) return '0 B';
    const units = ['B', 'KB', 'MB', 'GB', 'TB'];
    const i = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
    const val = bytes / Math.pow(1024, i);
    return `${val >= 100 || i === 0 ? val.toFixed(0) : val >= 10 ? val.toFixed(1) : val.toFixed(2)} ${units[i]}`;
  }

  // Squarified Treemap algorithm (Bruls, Huizing, van Wijk)
  function squarifyLayout(items, x, y, w, h) {
    const valid = items.filter((it) => it.size > 0);
    if (!valid.length || w <= 2 || h <= 2) return [];
    const total = valid.reduce((acc, it) => acc + it.size, 0);
    if (total <= 0) return [];

    const scale = (w * h) / total;
    const normalized = valid.map((it) => ({ item: it, area: it.size * scale }));
    const rects = [];

    function worstAspect(row, shortSide) {
      if (!row.length || shortSide <= 0) return Infinity;
      let sum = 0;
      let maxA = 0;
      let minA = Infinity;
      for (const r of row) {
        sum += r.area;
        if (r.area > maxA) maxA = r.area;
        if (r.area < minA) minA = r.area;
      }
      if (minA <= 0) return Infinity;
      const s2 = shortSide * shortSide;
      const sum2 = sum * sum;
      return Math.max((s2 * maxA) / sum2, sum2 / (s2 * minA));
    }

    let rx = x;
    let ry = y;
    let rw = w;
    let rh = h;
    let idx = 0;

    while (idx < normalized.length && rw > 1 && rh > 1) {
      const horizontal = rw >= rh;
      const shortSide = horizontal ? rh : rw;
      const row = [normalized[idx++]];
      let bestWorst = worstAspect(row, shortSide);

      while (idx < normalized.length) {
        const next = normalized[idx];
        row.push(next);
        const w2 = worstAspect(row, shortSide);
        if (w2 <= bestWorst) {
          bestWorst = w2;
          idx++;
        } else {
          row.pop();
          break;
        }
      }

      const rowArea = row.reduce((a, r) => a + r.area, 0);
      const thickness = rowArea / shortSide;

      let offset = 0;
      for (const r of row) {
        const len = r.area / Math.max(thickness, 0.001);
        if (horizontal) {
          rects.push({ item: r.item, x: rx, y: ry + offset, w: thickness, h: len });
        } else {
          rects.push({ item: r.item, x: rx + offset, y: ry, w: len, h: thickness });
        }
        offset += len;
      }

      if (horizontal) {
        rx += thickness;
        rw -= thickness;
      } else {
        ry += thickness;
        rh -= thickness;
      }
    }
    return rects;
  }

  function hexToRgba(hex, alpha) {
    const clean = (hex || '#1A73E8').replace('#', '');
    const n = parseInt(clean, 16);
    const r = (n >> 16) & 255;
    const g = (n >> 8) & 255;
    const b = n & 255;
    return `rgba(${r}, ${g}, ${b}, ${alpha})`;
  }

  function roundRectPath(ctx, x, y, w, h, r) {
    const rad = Math.min(r, w / 2, h / 2);
    ctx.beginPath();
    ctx.moveTo(x + rad, y);
    ctx.arcTo(x + w, y, x + w, y + h, rad);
    ctx.arcTo(x + w, y + h, x, y + h, rad);
    ctx.arcTo(x, y + h, x, y, rad);
    ctx.arcTo(x, y, x + w, y, rad);
    ctx.closePath();
  }

  const treemapState = {
    canvas: null,
    data: null,
    rects: [],
    hovered: null,
    onDrill: null,
    tooltipEl: null,
  };

  function drawTreemap() {
    const { canvas, data, hovered } = treemapState;
    if (!canvas || !data) return;

    const parent = canvas.parentElement;
    const cw = Math.max(parent.clientWidth - 20, 100);
    const ch = Math.max(parent.clientHeight - 20, 100);
    const dpr = window.devicePixelRatio || 1;

    canvas.width = Math.floor(cw * dpr);
    canvas.height = Math.floor(ch * dpr);
    canvas.style.width = `${cw}px`;
    canvas.style.height = `${ch}px`;

    const ctx = canvas.getContext('2d');
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const isDark = document.documentElement.getAttribute('data-theme') === 'dark';
    ctx.fillStyle = isDark ? '#131314' : '#F8F9FA';
    ctx.fillRect(0, 0, cw, ch);

    const items = data.children && data.children.length ? data.children : [data];
    const rects = squarifyLayout(items, 2, 2, cw - 4, ch - 4);
    treemapState.rects = rects;

    const palette = [
      '#1A73E8', '#34A853', '#FBBC04', '#EA4335',
      '#9334E6', '#00ACC1', '#F06292', '#FF7043',
      '#5C6BC0', '#26A69A', '#8D6E63', '#78909C',
    ];

    rects.forEach((r, idx) => {
      const gap = 2.5;
      const x = r.x + gap;
      const y = r.y + gap;
      const w = r.w - gap * 2;
      const h = r.h - gap * 2;
      if (w <= 2 || h <= 2) return;

      const baseColor = r.item.isDir ? palette[idx % palette.length] : (r.item.color || palette[idx % palette.length]);
      const isHover = hovered && hovered.item === r.item;

      roundRectPath(ctx, x, y, w, h, 8);
      ctx.fillStyle = hexToRgba(baseColor, isHover ? (isDark ? 0.42 : 0.28) : (isDark ? 0.26 : 0.14));
      ctx.fill();

      ctx.lineWidth = isHover ? 2 : 1;
      ctx.strokeStyle = isHover ? baseColor : hexToRgba(baseColor, isDark ? 0.55 : 0.42);
      ctx.stroke();

      // Subtle top accent bar for folders
      if (r.item.isDir && w > 34 && h > 22) {
        ctx.save();
        roundRectPath(ctx, x, y, w, h, 8);
        ctx.clip();
        ctx.fillStyle = baseColor;
        ctx.fillRect(x, y, w, 3.5);
        ctx.restore();
      }

      // Draw crisp label if tile is large enough
      if (w > 54 && h > 30) {
        ctx.save();
        roundRectPath(ctx, x + 6, y + 6, w - 12, h - 12, 4);
        ctx.clip();

        ctx.fillStyle = isDark ? '#E3E3E3' : '#202124';
        ctx.font = '600 12.5px "Segoe UI", sans-serif';
        ctx.textBaseline = 'top';
        const title = r.item.name.length > 28 ? r.item.name.slice(0, 26) + '…' : r.item.name;
        ctx.fillText(title, x + 9, y + 10);

        if (h > 46) {
          ctx.fillStyle = isDark ? '#C4C7C5' : '#5F6368';
          ctx.font = '500 11.5px "Segoe UI", sans-serif';
          const pct = data.size > 0 ? ((r.item.size / data.size) * 100).toFixed(1) : '0.0';
          ctx.fillText(`${formatBytes(r.item.size)} · ${pct}%`, x + 9, y + 28);
        }
        ctx.restore();
      }
    });
  }

  function initTreemap(canvas, tooltipEl, onDrill) {
    treemapState.canvas = canvas;
    treemapState.tooltipEl = tooltipEl;
    treemapState.onDrill = onDrill;

    function hitTest(clientX, clientY) {
      const rect = canvas.getBoundingClientRect();
      const mx = clientX - rect.left;
      const my = clientY - rect.top;
      return treemapState.rects.find(
        (r) => mx >= r.x && mx <= r.x + r.w && my >= r.y && my <= r.y + r.h
      ) || null;
    }

    canvas.addEventListener('mousemove', (e) => {
      const hit = hitTest(e.clientX, e.clientY);
      if (hit !== treemapState.hovered) {
        treemapState.hovered = hit;
        drawTreemap();
      }
      if (hit && treemapState.data) {
        const pct = treemapState.data.size > 0
          ? ((hit.item.size / treemapState.data.size) * 100).toFixed(1)
          : '0.0';
        const typeText = hit.item.isDir ? `Thư mục · ${hit.item.fileCount.toLocaleString('vi-VN')} tệp` : 'Tệp';
        tooltipEl.innerHTML = `
          <div class="tt-name">${escapeHtml(hit.item.name)}</div>
          <div class="tt-meta"><strong>${formatBytes(hit.item.size)}</strong> (${pct}%) · ${typeText}</div>
          <div class="tt-path">${escapeHtml(hit.item.path)}</div>
        `;
        tooltipEl.classList.remove('hidden');
        const tw = tooltipEl.offsetWidth;
        const th = tooltipEl.offsetHeight;
        let left = e.clientX + 14;
        let top = e.clientY + 14;
        if (left + tw > window.innerWidth - 12) left = e.clientX - tw - 14;
        if (top + th > window.innerHeight - 12) top = e.clientY - th - 14;
        tooltipEl.style.left = `${left}px`;
        tooltipEl.style.top = `${top}px`;
      } else {
        tooltipEl.classList.add('hidden');
      }
    });

    canvas.addEventListener('mouseleave', () => {
      treemapState.hovered = null;
      tooltipEl.classList.add('hidden');
      drawTreemap();
    });

    canvas.addEventListener('click', (e) => {
      const hit = hitTest(e.clientX, e.clientY);
      if (hit && hit.item.isDir && hit.item.id !== treemapState.data?.id && treemapState.onDrill) {
        tooltipEl.classList.add('hidden');
        treemapState.onDrill(hit.item.id);
      }
    });

    const ro = new ResizeObserver(() => drawTreemap());
    ro.observe(canvas.parentElement);
  }

  function updateTreemap(data) {
    treemapState.data = data;
    treemapState.hovered = null;
    drawTreemap();
  }

  function renderDonut(containerEl, legendEl, categories, totalSize) {
    const size = 210;
    const stroke = 28;
    const r = (size - stroke) / 2;
    const c = 2 * Math.PI * r;
    let offset = 0;

    const segments = categories
      .filter((cat) => cat.bytes > 0)
      .map((cat) => {
        const frac = totalSize > 0 ? cat.bytes / totalSize : 0;
        const dash = Math.max(frac * c - 2, 1.5);
        const seg = `<circle cx="${size / 2}" cy="${size / 2}" r="${r}" fill="none" stroke="${cat.color}" stroke-width="${stroke}" stroke-dasharray="${dash} ${c}" stroke-dashoffset="${-offset}" transform="rotate(-90 ${size / 2} ${size / 2})"></circle>`;
        offset += frac * c;
        return seg;
      })
      .join('');

    containerEl.innerHTML = `
      <svg viewBox="0 0 ${size} ${size}" width="210" height="210">
        <circle cx="${size / 2}" cy="${size / 2}" r="${r}" fill="none" stroke="var(--border)" stroke-width="${stroke}"></circle>
        ${segments}
        <text x="50%" y="47%" text-anchor="middle" fill="var(--text)" font-size="18" font-weight="600">${formatBytes(totalSize)}</text>
        <text x="50%" y="59%" text-anchor="middle" fill="var(--text-muted)" font-size="11.5">Tổng dung lượng</text>
      </svg>
    `;

    legendEl.innerHTML = categories
      .map(
        (cat) => `
        <div class="donut-row">
          <div class="donut-row-left">
            <span class="legend-dot" style="background:${cat.color}"></span>
            <span>${escapeHtml(cat.label)}</span>
          </div>
          <div class="donut-row-right">${formatBytes(cat.bytes)} <span class="muted-sm">(${cat.percent.toFixed(1)}%)</span></div>
        </div>
      `
      )
      .join('');
  }

  function renderExtBars(containerEl, extensions) {
    if (!extensions.length) {
      containerEl.innerHTML = '<div class="empty-state">Không có dữ liệu phần mở rộng.</div>';
      return;
    }
    const maxBytes = Math.max(...extensions.map((e) => e.bytes), 1);
    containerEl.innerHTML = extensions
      .map((e) => {
        const widthPct = Math.max((e.bytes / maxBytes) * 100, 2);
        return `
          <div class="ext-row">
            <span class="ext-name" title="${escapeHtml(e.ext)}">${escapeHtml(e.ext)}</span>
            <div class="ext-track">
              <div class="ext-fill" style="width:${widthPct.toFixed(1)}%;background:${e.color}"></div>
            </div>
            <span class="size-cell">${formatBytes(e.bytes)}</span>
            <span class="pct-num">${e.percent.toFixed(1)}%</span>
          </div>
        `;
      })
      .join('');
  }

  function escapeHtml(s) {
    return String(s ?? '')
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  return {
    formatBytes,
    escapeHtml,
    initTreemap,
    updateTreemap,
    redrawTreemap: drawTreemap,
    renderDonut,
    renderExtBars,
  };
})();

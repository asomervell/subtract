const iconFiles = new Map([
  ['com.system76.cosmicedit', ['editor', 'com.system76.CosmicEdit.svg']],
  ['com.system76.cosmicfiles', ['files', 'com.system76.CosmicFiles.svg']],
  ['com.system76.cosmicterm', ['terminal', 'com.system76.CosmicTerm.svg']],
  ['com.subtractos.editor', ['editor']],
  ['com.subtractos.terminal', ['terminal']],
  ['grok-bot', ['grok', 'grok-bot.png']],
  ['com.subtractos.ohmypi', ['oh-my-pi', 'oh-my-pi.svg']],
]);

function iconFor(window) {
  const key = (window.appId || '').toLowerCase();
  if (iconFiles.has(key)) return iconFiles.get(key);
  const title = (window.title || '').toLowerCase();
  if (title.includes('grok bot')) return ['grok'];
  if (title === 'oh my pi') return ['oh-my-pi'];
  if (title.includes('editor')) return ['editor'];
  if (title.includes('terminal')) return ['terminal'];
  return ['window'];
}

export function setDockIcon(button, window, theme, assetsAvailable) {
  const [kind, file] = iconFor(window);
  const scheme = theme === 'stone' ? 'dark' : 'light';
  const folder = file?.startsWith('com.system76.') ? `${scheme}/` : '';
  const url = assetsAvailable && file ? `/workspace-assets/icons/${folder}${file}` : '';
  const source = url || kind;
  if (button.dataset.iconSource === source) return;
  button.dataset.iconSource = source;
  button.dataset.appIcon = kind;

  const fallback = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  fallback.classList.add('dock-icon');
  fallback.setAttribute('viewBox', '0 0 32 32');
  fallback.setAttribute('aria-hidden', 'true');
  const glyph = document.createElementNS(fallback.namespaceURI, 'use');
  glyph.setAttribute('href', `/icons.svg#${kind}`);
  fallback.append(glyph);
  button.replaceChildren(fallback);
  if (!url) return;

  const icon = new Image(36, 36);
  icon.className = 'dock-icon';
  icon.alt = '';
  icon.addEventListener('load', () => {
    if (button.dataset.iconSource === source) button.replaceChildren(icon);
  }, { once: true });
  icon.src = url;
}

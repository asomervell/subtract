const themes = ['paper', 'stone'];
const key = 'subtract.workspace.theme';
const root = document.documentElement;
const browserTheme = document.querySelector('meta[name="theme-color"]');

export function bindAppearance(menu, onChange) {
  const system = matchMedia('(prefers-color-scheme: dark)');
  let connected = false;
  let localOnly = false;
  let applied;
  let pending = Promise.resolve();
  let selected;
  try {
    const saved = localStorage.getItem(key);
    if (themes.includes(saved)) selected = saved;
  } catch {
    // The appearance still applies for this browser tab.
  }

  function setAppearance(value) {
    menu.value = value;
    root.dataset.theme = value;
    browserTheme.content = value === 'stone' ? '#1a1a19' : '#fcfcfa';
    onChange();
    sync();
  }

  function sync() {
    if (!connected || localOnly) return;
    pending = pending.then(async () => {
      const theme = menu.value;
      if (localOnly || theme === applied) return;
      try {
        const response = await fetch('/appearance', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ scheme: theme === 'stone' ? 'dark' : 'light' }),
          signal: AbortSignal.timeout(5000),
        });
        if (response.status === 404 || response.status === 405) {
          localOnly = true;
          return;
        }
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        applied = theme;
        root.dataset.workspaceAssets = '';
        menu.setCustomValidity('');
        onChange();
      } catch (error) {
        menu.setCustomValidity('Could not apply appearance to the workspace.');
        menu.reportValidity();
        console.error('Could not apply workspace appearance.', error);
      }
    });
  }

  setAppearance(selected ?? (system.matches ? 'stone' : 'paper'));
  menu.addEventListener('change', () => {
    selected = menu.value;
    try {
      localStorage.setItem(key, selected);
    } catch {
      // The appearance still applies for this browser tab.
    }
    setAppearance(selected);
  });
  system.addEventListener('change', ({ matches }) => {
    if (!selected) setAppearance(matches ? 'stone' : 'paper');
  });

  return {
    synced() {
      connected = true;
      applied = undefined;
      sync();
    },
  };
}

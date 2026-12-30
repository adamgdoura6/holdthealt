// The language menu: a button and a list that can be searched, in English or in the language's own name.
function languageMenu({ button, panel, search, list, nothing, changed, start = preferred() }) {
  const own = code => {
    const base = code.split(/[-_]/)[0];
    try {
      const name = new Intl.DisplayNames([base], { type: 'language', fallback: 'none' }).of(base);
      return name && name[0].toLocaleUpperCase(base) + name.slice(1);
    } catch { return ''; }
  };
  const plain = text => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

  const choices = LANGUAGES.map((language, i) => {
    const row = document.createElement('li'), native = own(language.code);
    row.id = `language-${i}`;
    row.role = 'option';
    row.append(language.name);
    if (native && native !== language.name) {
      const small = document.createElement('small');
      small.lang = language.code.split(/[-_]/)[0];
      small.textContent = native;
      row.append(small);
    }
    row.addEventListener('click', () => { choose(choices[i]); close(true); });
    row.addEventListener('pointermove', () => mark(choices[i], false));
    list.append(row);
    return { language, row, find: plain(`${language.name} ${native ?? ''}`) };
  });
  let chosen = null, marked = null;

  function choose(choice, tell = true) {
    const before = chosen;
    before?.row.setAttribute('aria-selected', 'false');
    chosen = choice;
    choice.row.setAttribute('aria-selected', 'true');
    button.querySelector('span').textContent = choice.language.name;
    if (tell && before && before !== choice) changed(choice.language);
  }

  function mark(choice, scroll = true) {
    marked?.row.classList.remove('marked');
    marked = choice;
    choice?.row.classList.add('marked');
    if (choice) search.setAttribute('aria-activedescendant', choice.row.id);
    else search.removeAttribute('aria-activedescendant');
    if (choice && scroll) choice.row.scrollIntoView({ block: 'nearest' });
  }

  const shown = () => choices.filter(choice => !choice.row.hidden);

  function filter() {
    const wanted = plain(search.value.trim());
    for (const choice of choices) choice.row.hidden = !choice.find.includes(wanted);
    // Names that start with the letters come before names that only contain them.
    const found = shown();
    nothing.hidden = found.length > 0;
    mark(wanted ? found.find(choice => choice.find.startsWith(wanted)) ?? found[0] ?? null : chosen);
  }

  function open() {
    const { top, bottom } = panel.parentElement.getBoundingClientRect();
    const above = top > innerHeight - bottom;
    panel.classList.toggle('above', above);
    panel.style.height = `${Math.max(220, Math.min(400, (above ? top : innerHeight - bottom) - 24))}px`;
    panel.hidden = false;
    button.setAttribute('aria-expanded', 'true');
    search.value = '';
    filter();
    list.scrollTop = chosen.row.offsetTop - list.offsetTop - list.clientHeight / 2;
    // On a phone this would bring up the keyboard and cover the list.
    if (!matchMedia('(pointer:coarse)').matches) search.focus({ preventScroll: true });
  }

  function close(refocus = false) {
    if (panel.hidden) return;
    panel.hidden = true;
    button.setAttribute('aria-expanded', 'false');
    if (refocus) button.focus({ preventScroll: true });
  }

  button.addEventListener('click', () => panel.hidden ? open() : close());
  button.addEventListener('keydown', event => {
    if (!['ArrowDown', 'ArrowUp'].includes(event.key) || !panel.hidden) return;
    event.preventDefault();
    open();
  });
  search.addEventListener('input', filter);
  search.addEventListener('keydown', event => {
    const step = { ArrowDown: 1, ArrowUp: -1, PageDown: 8, PageUp: -8 }[event.key];
    if (step) {
      const rows = shown(), at = rows.indexOf(marked);
      if (rows.length) mark(rows[Math.min(rows.length - 1, Math.max(0, at + step))]);
    } else if (event.key === 'Enter') {
      if (!marked) return;
      choose(marked);
      close(true);
    } else return;
    event.preventDefault();
  });
  panel.addEventListener('keydown', event => { 
    if (event.key !== 'Escape') return;
    event.preventDefault();
    close(true);
  });
  addEventListener('pointerdown', event => {
    if (!panel.contains(event.target) && !button.contains(event.target)) close();
  });
  panel.addEventListener('focusout', event => {
    if (event.relatedTarget && !panel.contains(event.relatedTarget) && event.relatedTarget !== button) close();
  });

  choose(choices.find(choice => choice.language.code === start));
  /** Shows another choice without reporting it as a change. */
  const select = code => choose(choices.find(choice => choice.language.code === code) ?? chosen, false);
  return { get language() { return chosen.language; }, close, select };
}

/** The first of the visitor's browser languages that we have, or English. */
function preferred() {
  const codes = LANGUAGES.map(language => language.code);
  for (const tag of navigator.languages ?? []) {
    const { language, script, region } = new Intl.Locale(tag).maximize();
    if (language === 'zh') return region === 'HK' || script === 'Hant' ? 'zh-Hant' : 'zh-Hans';
    if (language === 'sr') return script === 'Latn' ? 'sr_latn' : 'sr';
    if (language === 'uz') return script === 'Cyrl' ? 'uz-Cyrl' : 'uz-Latn';
    if (language === 'ku') return 'ku-Kurmanji';
    if (language === 'ckb') return 'ku-Sorani';
    if (language === 'no' || language === 'nb') return 'no-Bokmål';
    if (language === 'nn') return 'no-Nynorsk';
    const found = [`${language}-${region}`, language].find(code => codes.includes(code));
    if (found) return found;
  }
  return 'en';
}

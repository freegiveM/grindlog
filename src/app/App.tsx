import { useEffect, useState } from 'react';

import { startUpdateChecks } from '../features/update/store';
import { UpdateNotice } from '../features/update/UpdateSection';
import '../styles/update.css';
import { Icon } from '../components/Icon';
import { onQuickEntry } from '../lib/desktop';
import { applyTheme } from '../lib/theme';
import { repo } from '../repository';
import { NavContext, type Navigate } from './nav';
import { ROUTES } from './routes';

interface Location {
  id: string;
  day?: string;
  /** Bumped by each quick-entry request so Today remounts focused. */
  quick?: number;
}

export function App() {
  const [loc, setLoc] = useState<Location>({ id: ROUTES[0].id });
  const Page = (ROUTES.find((r) => r.id === loc.id) ?? ROUTES[0]).page;
  const navigate: Navigate = (id, day) => setLoc({ id, day });

  useEffect(startUpdateChecks, []);

  // The cached theme is applied before render; this syncs it with saved settings.
  useEffect(() => {
    repo.settings.get().then(
      (s) => applyTheme(s.theme),
      () => {},
    );
  }, []);

  useEffect(
    () => onQuickEntry(() => setLoc((l) => ({ id: 'today', quick: (l.quick ?? 0) + 1 }))),
    [],
  );

  return (
    <NavContext.Provider value={navigate}>
      <div className="app">
        <nav className="sidebar" aria-label="主导航">
          <div className="brand" title="Grindlog">
            G
          </div>
          {ROUTES.map((r) => (
            <button
              key={r.id}
              className="nav-item"
              aria-current={r.id === loc.id ? 'page' : undefined}
              disabled={!r.page}
              title={r.page ? r.label : `${r.label}（即将推出）`}
              onClick={() => navigate(r.id)}
            >
              <Icon name={r.icon} />
              <span>{r.label}</span>
            </button>
          ))}
          <UpdateNotice onOpen={() => navigate('settings')} />
        </nav>
        <main className="main">
          {Page && (
            <Page
              key={`${loc.id}:${loc.day ?? ''}:${loc.quick ?? 0}`}
              initialDay={loc.day}
              focusQuick={!!loc.quick}
            />
          )}
        </main>
      </div>
    </NavContext.Provider>
  );
}

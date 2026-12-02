import { useState } from 'react';

import { Icon } from '../components/Icon';
import { NavContext, type Navigate } from './nav';
import { ROUTES } from './routes';

interface Location {
  id: string;
  day?: string;
}

export function App() {
  const [loc, setLoc] = useState<Location>({ id: ROUTES[0].id });
  const Page = (ROUTES.find((r) => r.id === loc.id) ?? ROUTES[0]).page;
  const navigate: Navigate = (id, day) => setLoc({ id, day });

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
        </nav>
        <main className="main">
          {Page && <Page key={`${loc.id}:${loc.day ?? ''}`} initialDay={loc.day} />}
        </main>
      </div>
    </NavContext.Provider>
  );
}

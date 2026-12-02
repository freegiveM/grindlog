import { useState } from 'react';

import { Icon } from '../components/Icon';
import { ROUTES } from './routes';

export function App() {
  const [active, setActive] = useState(ROUTES[0].id);
  const Page = (ROUTES.find((r) => r.id === active) ?? ROUTES[0]).page;

  return (
    <div className="app">
      <nav className="sidebar" aria-label="主导航">
        <div className="brand" title="Grindlog">
          G
        </div>
        {ROUTES.map((r) => (
          <button
            key={r.id}
            className="nav-item"
            aria-current={r.id === active ? 'page' : undefined}
            disabled={!r.page}
            title={r.page ? r.label : `${r.label}（即将推出）`}
            onClick={() => setActive(r.id)}
          >
            <Icon name={r.icon} />
            <span>{r.label}</span>
          </button>
        ))}
      </nav>
      <main className="main">{Page && <Page />}</main>
    </div>
  );
}

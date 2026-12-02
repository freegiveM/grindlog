import { createContext, useContext } from 'react';

/** Props every routed page receives. */
export interface PageProps {
  /** Day to open on (e.g. jumping from History to Today). */
  initialDay?: string;
  /** Focus the quick-entry bar on mount (tray menu / global shortcut). */
  focusQuick?: boolean;
}

export type Navigate = (route: string, day?: string) => void;

export const NavContext = createContext<Navigate>(() => {});

export const useNavigate = () => useContext(NavContext);

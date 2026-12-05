import { useEffect, useState } from 'react';

import { onSyncUpdated } from './desktop';

/** Bumped whenever a sync applied remote changes; add it to data-loading effect deps. */
export function useSyncVersion(): number {
  const [version, setVersion] = useState(0);
  useEffect(() => onSyncUpdated(() => setVersion((v) => v + 1)), []);
  return version;
}

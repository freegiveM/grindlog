import type { ComponentType } from 'react';

import type { IconName } from '../components/Icon';
import { TodayPage } from '../pages/TodayPage';

export interface Route {
  id: string;
  label: string;
  icon: IconName;
  /** Pages without a component are shown as "coming soon". */
  page?: ComponentType;
}

export const ROUTES: Route[] = [
  { id: 'today', label: '今日', icon: 'today', page: TodayPage },
  { id: 'history', label: '历史', icon: 'history' },
  { id: 'review', label: '复习', icon: 'review' },
  { id: 'galaxy', label: '星图', icon: 'galaxy' },
  { id: 'settings', label: '设置', icon: 'settings' },
];

import type { ComponentType } from 'react';

import type { IconName } from '../components/Icon';
import { GalaxyPage } from '../pages/GalaxyPage';
import { HistoryPage } from '../pages/HistoryPage';
import { ListsPage } from '../pages/ListsPage';
import { ReviewPage } from '../pages/ReviewPage';
import { SettingsPage } from '../pages/SettingsPage';
import { StatsPage } from '../pages/StatsPage';
import { StudyPage } from '../pages/StudyPage';
import { TodayPage } from '../pages/TodayPage';
import type { PageProps } from './nav';

export interface Route {
  id: string;
  label: string;
  icon: IconName;
  /** Pages without a component are shown as "coming soon". */
  page?: ComponentType<PageProps>;
}

export const ROUTES: Route[] = [
  { id: 'today', label: '今日', icon: 'today', page: TodayPage },
  { id: 'history', label: '历史', icon: 'history', page: HistoryPage },
  { id: 'study', label: '卡片', icon: 'list', page: StudyPage },
  { id: 'review', label: '复习', icon: 'review', page: ReviewPage },
  { id: 'lists', label: '题单', icon: 'list', page: ListsPage },
  { id: 'stats', label: '统计', icon: 'chart', page: StatsPage },
  { id: 'galaxy', label: '星图', icon: 'galaxy', page: GalaxyPage },
  { id: 'settings', label: '设置', icon: 'settings', page: SettingsPage },
];

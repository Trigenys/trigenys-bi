import React from 'react';
import {
  BarChart3,
  Table,
  Layers,
  Sliders,
  LayoutDashboard,
  Search,
  ShieldCheck,
  HelpCircle,
  Code2,
  Zap,
  Sun,
  Moon,
} from 'lucide-react';
import { useShallow } from 'zustand/react/shallow';
import { useBiStore } from '../../store/useBiStore';
import { ActiveView } from '../../types/bi';
import { useTranslation } from '../../i18n';
import { useUiPrefs } from '../../store/useUiPrefs';
import { showNavigationView } from '../../lib/workspaceMode';

export const SidebarNav: React.FC = React.memo(() => {
  const { activeView, setActiveView, setLimitationsModalOpen, isDarkMode, toggleThemeMode } = useBiStore(useShallow(s => ({
    activeView: s.activeView,
    setActiveView: s.setActiveView,
    setLimitationsModalOpen: s.setLimitationsModalOpen,
    isDarkMode: s.isDarkMode,
    toggleThemeMode: s.toggleThemeMode,
  })));
  const { t } = useTranslation();
  const mode = useUiPrefs(s => s.workspaceMode);

  const navItems: { view: ActiveView; label: string; icon: any }[] = [
    { view: 'report', label: t.nav.report, icon: BarChart3 },
    { view: 'data', label: t.nav.data, icon: Table },
    { view: 'model', label: t.nav.model, icon: Layers },
    { view: 'query', label: t.nav.query, icon: Sliders },
    { view: 'daxquery', label: t.nav.daxquery, icon: Code2 },
    { view: 'daxcompliance', label: t.nav.daxcompliance || 'Conformidade DAX', icon: Zap },
    { view: 'metabase', label: t.nav.metabase, icon: Search },
    { view: 'dashboard', label: t.nav.dashboard, icon: LayoutDashboard },
    { view: 'governance', label: t.nav.governance, icon: ShieldCheck },
  ];

  return (
    <div className="w-14 bg-slate-900 border-r border-slate-800 flex flex-col items-center justify-between py-2 select-none z-20">
      {/* Top Icons */}
      <div className="flex flex-col items-center gap-1.5 w-full">
        {navItems.filter(item => showNavigationView(mode, item.view, activeView)).map(item => {
          const Icon = item.icon;
          const isActive = activeView === item.view;
          return (
            <button
              key={item.view}
              onClick={() => setActiveView(item.view)}
              title={item.label}
              aria-label={item.label}
              aria-current={isActive ? 'page' : undefined}
              className={`relative w-10 h-10 flex items-center justify-center rounded-lg transition-all ${
                isActive
                  ? 'bg-amber-400 text-slate-950 font-bold shadow-md shadow-amber-400/20'
                  : 'text-slate-400 hover:text-white hover:bg-slate-800/80'
              }`}
            >
              <Icon className="w-5 h-5" />
              {isActive && (
                <div className="absolute -left-1 top-1/2 -translate-y-1/2 w-1 h-5 bg-amber-400 rounded-r"></div>
              )}
            </button>
          );
        })}
      </div>

      {/* Bottom Icons: Theme Toggle & Help */}
      <div className="flex flex-col items-center gap-1.5">
        <button
          onClick={toggleThemeMode}
          title={isDarkMode ? 'Alternar para Modo Claro' : 'Alternar para Modo Escuro'}
          aria-label={isDarkMode ? 'Alternar para Modo Claro' : 'Alternar para Modo Escuro'}
          className="w-9 h-9 flex items-center justify-center rounded-lg text-slate-400 hover:text-amber-400 hover:bg-slate-800 transition-colors"
        >
          {isDarkMode ? <Sun className="w-4 h-4 text-amber-400" /> : <Moon className="w-4 h-4 text-slate-300" />}
        </button>
        <button
          onClick={() => setLimitationsModalOpen(true)}
          title={t.nav.limitations}
          className="w-9 h-9 flex items-center justify-center rounded-lg text-slate-400 hover:text-amber-400 hover:bg-slate-800 transition-colors"
        >
          <HelpCircle className="w-5 h-5" />
        </button>
      </div>
    </div>
  );
});

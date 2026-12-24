import { useCallback } from 'react';
import { translate } from '../services/i18n';
import { usePreferences } from './usePreferences';

export function useT() {
  const { prefs } = usePreferences();
  const language = prefs.language;
  return useCallback(
    (key: string, vars?: Record<string, string | number>) => translate(language, key, vars),
    [language],
  );
}

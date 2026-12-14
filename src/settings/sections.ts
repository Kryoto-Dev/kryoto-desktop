export type SettingsSection =
  | 'profile'
  | 'appearance'
  | 'notifications'
  | 'security'
  | 'support'
  | 'general'
  /** How the app looks and sounds: theme, text size, graphics, the pet, sounds. */
  | 'display'
  /** Phone and Controller. */
  | 'devices'
  | 'storage'
  | 'downloads'
  | 'sounds'
  /** Chat and calls on this PC: keys, message settings, microphone and speaker. */
  | 'chat'
  | 'runtimes'
  | 'phone'
  | 'controller'
  | 'compat'
  | 'developer'
  | 'logs'
  /** Achievements and saves on the account, and how this PC syncs them. */
  | 'cloud'
  /** The old name of Cloud, still asked for by older links. */
  | 'achievements'
  /** Your own servers for saves and achievements, and debrid. */
  | 'patchbay'
  /** Headset runtimes, and what a VR game starts first. */
  | 'vr'

/** kryo.to's settings, by the fragment that opens each category there. */
export const WEB_SECTIONS: Partial<Record<SettingsSection, string>> = {
  profile: 'profile',
  appearance: 'appearance',
  notifications: 'notifications',
  security: 'password',
  support: 'donations',
}

export const isWebSection = (s: SettingsSection) => s in WEB_SECTIONS

import pkg from '../package.json';

declare const __APP_BUILD_DATE__: string | undefined;

/**
 * VetroBI Official Application Version
 * Strictly dynamic from package.json version.
 * Decoupled from internal migration schema version (which is numeric V10).
 */
export const APP_VERSION: string = pkg.version;
export const APP_NAME = 'VetroBI';
export const APP_BUILD_DATE: string =
  typeof __APP_BUILD_DATE__ !== 'undefined' ? __APP_BUILD_DATE__ : new Date().toISOString();
export const LICENSE_NAME = 'Zero-Clause BSD (0BSD)';

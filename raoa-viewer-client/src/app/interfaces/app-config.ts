export interface LoginProvider {
  id: string;
  title: string;
  /** google or oidc (the Rust client needs it) */
  kind?: string;
  issuer: string;
  clientId: string;
}

export interface AppConfig {
  googleClientId: string;
  /** the identity providers the user can choose; missing at a server that knows Google only */
  loginProviders?: LoginProvider[];
}

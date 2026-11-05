/** Serialises background draft writes; failed revisions remain retryable. */
export class DraftSaver {
  private saved = -1;
  private pending: Promise<void> | null = null;
  async save(rev: number, write: () => Promise<void>) {
    if (this.pending || this.saved === rev) return;
    this.pending = write();
    try { await this.pending; this.saved = rev; } finally { this.pending = null; }
  }
  async wait() { await this.pending?.catch(() => {}); }
  reset() { this.saved = -1; }
}

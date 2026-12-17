import { z } from 'zod';

// The content policy forbids building code from strings, and zod probes for that when its first schema is
// made. Imported first by each page, so no probe runs and the policy blocks nothing.
z.config({ jitless: true });

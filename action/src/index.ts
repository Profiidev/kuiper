import * as core from '@actions/core';
import { post, run } from './run';

// Both never reject: every error is routed to core.setFailed.
// oxlint-disable-next-line no-void
void (core.getState('isPost') ? post() : run());

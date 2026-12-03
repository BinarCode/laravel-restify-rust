<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Actions;

use Binaryk\LaravelRestify\Actions\DestructiveAction;
use Binaryk\LaravelRestify\Http\Requests\ActionRequest;
use Illuminate\Http\JsonResponse;
use Illuminate\Support\Collection;

/**
 * A destructive index action: soft-deletes the posts listed in `repositories`.
 */
class ArchivePostsAction extends DestructiveAction
{
    public function handle(ActionRequest $request, Collection $models): JsonResponse
    {
        $models->each->delete();

        return ok();
    }
}

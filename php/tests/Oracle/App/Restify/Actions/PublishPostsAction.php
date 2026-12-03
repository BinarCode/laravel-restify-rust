<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Actions;

use Binaryk\LaravelRestify\Actions\Action;
use Binaryk\LaravelRestify\Http\Requests\ActionRequest;
use Illuminate\Http\JsonResponse;
use Illuminate\Support\Collection;

/**
 * An index action: publishes the posts listed in `repositories`.
 */
class PublishPostsAction extends Action
{
    public function handle(ActionRequest $request, Collection $models): JsonResponse
    {
        $models->each->update(['published_at' => now()]);

        return data(['published' => $models->pluck('id')->all()]);
    }
}

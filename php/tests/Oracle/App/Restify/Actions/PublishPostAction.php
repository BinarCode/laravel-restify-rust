<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Actions;

use Binaryk\LaravelRestify\Actions\Action;
use Binaryk\LaravelRestify\Http\Requests\ActionRequest;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Post;
use Illuminate\Http\JsonResponse;

/**
 * A show action: publishes the post in the URL.
 */
class PublishPostAction extends Action
{
    public function handle(ActionRequest $request, Post $post): JsonResponse
    {
        $post->update(['published_at' => now()]);

        return ok('Post published.');
    }
}

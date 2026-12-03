<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Policies;

use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Comment;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\User;

/**
 * A flagged comment is visible to admins only.
 */
class CommentPolicy
{
    public function allowRestify(User $user): bool
    {
        return true;
    }

    public function show(User $user, Comment $comment): bool
    {
        return $user->isAdmin() || $comment->flagged_reason === null;
    }

    public function store(User $user): bool
    {
        return true;
    }

    public function update(User $user, Comment $comment): bool
    {
        return $comment->user_id === $user->id;
    }

    public function delete(User $user, Comment $comment): bool
    {
        return $user->isAdmin() || $comment->user_id === $user->id;
    }
}

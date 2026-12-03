<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Models;

use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\UserRepository;
use Illuminate\Contracts\Auth\MustVerifyEmail;
use Illuminate\Notifications\Notifiable;

/**
 * The blog's user as an application that verifies email addresses has it: `MustVerifyEmail`, so registering mails a
 * verification link, and `Notifiable`, so the link can be mailed.
 *
 * Only the scenarios that verify emails use it, through their `config` (`restify.auth.user_model`), so the other
 * cassettes keep the blog's plain user. It is the same `users` table under the same morph name, `user`.
 *
 * Restify shows a model through the repository of its exact class, so when this class is first used it becomes the
 * users repository's model. Without that, the answers of register and verify would show it through no repository.
 * The change lasts for the PHP process, and each scenario runs in its own one.
 */
class VerifiableUser extends User implements MustVerifyEmail
{
    use Notifiable;

    protected $table = 'users';

    protected static function booted(): void
    {
        UserRepository::$model = static::class;
    }

    public function getMorphClass(): string
    {
        return 'user';
    }
}

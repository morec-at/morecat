package morecat

import java.net.URI
import zio.*
import zio.http.*

object Main extends ZIOAppDefault:
  private[morecat] val routes = routesWithTokenVerification(_ => ZIO.succeed(false))

  private[morecat] def routesWithTokenVerification(verifyToken: String => Task[Boolean]) =
    Routes(
      Method.GET / "health" -> handler(Response.ok),
      Method.GET / "api" / "session" -> handler { (request: Request) =>
        request.header(Header.Authorization) match
          case Some(Header.Authorization.Bearer(token)) =>
            verifyToken(token.value.mkString).orDie.map { authorized =>
              if authorized then Response.ok else Response.status(Status.Unauthorized)
            }
          case _ => ZIO.succeed(Response.status(Status.Unauthorized))
      }
    )

  private[morecat] def startupRoutes =
    for
      issuer <- System.env("AUTH0_ISSUER")
      audience <- System.env("AUTH0_AUDIENCE")
      operator <- System.env("AUTH0_OPERATOR_SUB")
      jwksUrl <- System.env("AUTH0_JWKS_URL")
      configuredRoutes <- (issuer, audience, operator, jwksUrl) match
        case (None, None, None, None) => ZIO.succeed(routes)
        case (Some(iss), Some(aud), Some(sub), Some(url))
            if List(iss, aud, sub, url).forall(value => !value.isBlank) =>
          ZIO.attempt {
            val uri = URI.create(url)
            require(
              uri.getHost != null && (uri.getScheme == "https" ||
                (uri.getScheme == "http" && uri.getHost == "127.0.0.1")),
              "AUTH0_JWKS_URL must use HTTPS or loopback HTTP"
            )
            routesWithTokenVerification(
              OperatorTokenVerifier.fromJwks(uri.toURL, iss, aud, sub).verify
            )
          }
        case _ =>
          ZIO.fail(
            new IllegalArgumentException(
              "Set AUTH0_ISSUER, AUTH0_AUDIENCE, AUTH0_OPERATOR_SUB, and AUTH0_JWKS_URL together"
            )
          )
    yield configuredRoutes

  def run =
    startupRoutes
      .flatMap(Server.serve(_))
      .provide(Server.defaultWith(_.binding("127.0.0.1", 8080)))

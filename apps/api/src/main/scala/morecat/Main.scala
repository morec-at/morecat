package morecat

import com.google.cloud.firestore.FirestoreOptions
import java.net.URI
import zio.*
import zio.http.*
import zio.json.*

object Main extends ZIOAppDefault:
  private final case class DraftResponse(
      articleId: String,
      title: String,
      body: String,
      sequence: Long
  ) derives JsonEncoder

  private final case class CreateDraftRequest(title: String, body: String) derives JsonDecoder
  private final case class UpdateDraftRequest(expectedSequence: Long, title: String, body: String)
      derives JsonDecoder
  private final case class CreatedDraft(articleId: String) derives JsonEncoder

  private[morecat] val routes = routesWithTokenVerification(_ => ZIO.succeed(false))

  private[morecat] def routesWithTokenVerification(
      verifyToken: String => Task[Boolean],
      loadDrafts: Option[Task[Map[String, RestoredDraft]]] = None,
      loadDraft: Option[String => Task[Option[RestoredDraft]]] = None,
      createDraft: Option[(String, String, String) => Task[Unit]] = None,
      updateDraft: Option[
        (String, Long, String, String) => Task[Either[DraftRevisionConflict, Long]]
      ] = None
  ) =
    val draftListResponse = loadDrafts match
      case None       => ZIO.succeed(Response.status(Status.NotImplemented))
      case Some(load) =>
        load.map { drafts =>
          val items = drafts.iterator.map { case (articleId, draft) =>
            draftResponse(articleId, draft)
          }.toList
          Response.json(items.toJson)
        }
    def withAuthor(request: Request, response: => Task[Response]): UIO[Response] =
      val unauthorized = ZIO.succeed(Response.status(Status.Unauthorized))
      request.header(Header.Authorization) match
        case Some(Header.Authorization.Bearer(token)) =>
          verifyToken(token.value.mkString).orDie.flatMap { authorized =>
            if authorized then response.orDie else unauthorized
          }
        case _ => unauthorized

    Routes(
      Method.GET / "health" -> handler(Response.ok),
      Method.GET / "api" / "session" -> handler { (request: Request) =>
        withAuthor(request, ZIO.succeed(Response.ok))
      },
      Method.GET / "api" / "drafts" -> handler { (request: Request) =>
        withAuthor(request, draftListResponse)
      },
      Method.POST / "api" / "drafts" -> handler { (request: Request) =>
        withAuthor(
          request,
          createDraft match
            case None       => ZIO.succeed(Response.status(Status.NotImplemented))
            case Some(save) =>
              request.body.asString.flatMap { body =>
                body.fromJson[CreateDraftRequest] match
                  case Right(draft) if isValidDraft(draft.title, draft.body) =>
                    for
                      articleId <- Random.nextUUID.map(_.toString)
                      _ <- save(articleId, draft.title, draft.body)
                    yield Response.json(CreatedDraft(articleId).toJson).status(Status.Created)
                  case _ => ZIO.succeed(Response.status(Status.BadRequest))
              }
        )
      },
      Method.GET / "api" / "drafts" / string("articleId") -> handler {
        (articleId: String, request: Request) =>
          withAuthor(
            request,
            loadDraft match
              case None       => ZIO.succeed(Response.status(Status.NotImplemented))
              case Some(load) =>
                load(articleId).map {
                  case Some(draft) => Response.json(draftResponse(articleId, draft).toJson)
                  case None        => Response.status(Status.NotFound)
                }
          )
      },
      Method.PUT / "api" / "drafts" / string("articleId") -> handler {
        (articleId: String, request: Request) =>
          withAuthor(
            request,
            updateDraft match
              case None       => ZIO.succeed(Response.status(Status.NotImplemented))
              case Some(save) =>
                request.body.asString.flatMap { body =>
                  body.fromJson[UpdateDraftRequest] match
                    case Right(draft)
                        if draft.expectedSequence > 0 && isValidDraft(draft.title, draft.body) =>
                      save(articleId, draft.expectedSequence, draft.title, draft.body).map {
                        case Left(_)         => Response.status(Status.Conflict)
                        case Right(sequence) =>
                          Response.json(
                            DraftResponse(articleId, draft.title, draft.body, sequence).toJson
                          )
                      }
                    case _ => ZIO.succeed(Response.status(Status.BadRequest))
                }
          )
      }
    )

  private def isValidDraft(title: String, body: String): Boolean =
    !title.contains('\u0000') && !body.contains('\u0000')

  private def draftResponse(articleId: String, draft: RestoredDraft): DraftResponse =
    DraftResponse(articleId, draft.title, draft.body, draft.sequence)

  private[morecat] def startupRoutes =
    for
      issuer <- System.env("AUTH0_ISSUER")
      audience <- System.env("AUTH0_AUDIENCE")
      author <- System.env("AUTH0_AUTHOR_SUB")
      jwksUrl <- System.env("AUTH0_JWKS_URL")
      configuredRoutes <- (issuer, audience, author, jwksUrl) match
        case (None, None, None, None) => ZIO.succeed(routes)
        case (Some(iss), Some(aud), Some(sub), Some(url))
            if List(iss, aud, sub, url).forall(value => !value.isBlank) =>
          for
            verifier <- ZIO.attempt {
              val uri = URI.create(url)
              require(
                uri.getHost != null && (uri.getScheme == "https" ||
                  (uri.getScheme == "http" && uri.getHost == "127.0.0.1")),
                "AUTH0_JWKS_URL must use HTTPS or loopback HTTP"
              )
              AuthorTokenVerifier.fromJwks(uri.toURL, iss, aud, sub)
            }
            projectId <- System.env("FIRESTORE_PROJECT_ID")
            store <- ZIO.foreach(projectId.filterNot(_.isBlank)) { id =>
              ZIO
                .acquireRelease(
                  ZIO.attemptBlocking(
                    FirestoreOptions.newBuilder().setProjectId(id).build().getService
                  )
                )(client => ZIO.attemptBlocking(client.close()).orDie)
                .map(new FirestoreDraftEventStore(_))
            }
          yield routesWithTokenVerification(
            verifier.verify,
            loadDrafts = store.map(_.listDrafts),
            loadDraft = store.map(_.restoreDraft),
            createDraft = store.map(_.saveNewDraft),
            updateDraft = store.map(_.saveDraft)
          )
        case _ =>
          ZIO.fail(
            new IllegalArgumentException(
              "Set AUTH0_ISSUER, AUTH0_AUDIENCE, AUTH0_AUTHOR_SUB, and AUTH0_JWKS_URL together"
            )
          )
    yield configuredRoutes

  def run =
    startupRoutes
      .flatMap(Server.serve(_))
      .provide(Scope.default, Server.defaultWith(_.binding("127.0.0.1", 8080)))
